//! Exercise the common Materials boundary independently of the letter command and renderer.
use super::*;
use crate::{
    application_packet::{Paragraph, ParagraphStyle},
    campaign_materials::{
        Draft,
        letter_draft::{
            Revision as LetterRevision,
            file_claims::{self, Admission, FileRequest, FileStatus, PreparedFile},
        },
    },
};

fn controlled_review(original: &Draft, revision: &LetterRevision) -> Result<PreparedFile, Error> {
    let literal = json!(revision);
    let bytes = crate::packet_export::doc_bytes(&[
        Paragraph {
            style: ParagraphStyle::Title,
            text: original.source.listing_title.clone(),
        },
        Paragraph {
            style: ParagraphStyle::Body,
            text: literal["wording"]["opening"].as_str().unwrap().to_owned(),
        },
    ])
    .map_err(|_| Error::StoreUnavailable)?;
    let review_digest =
        evidence_digest(&(original, revision, &bytes)).map_err(|_| Error::StoreUnavailable)?;
    Ok(PreparedFile {
        review_digest,
        bytes,
    })
}

fn reviewed_head(root: &Path, fixture: &standalone_letter::tests::LetterFixture) -> FileRequest {
    let original = fixture.originals[0].0.clone();
    let draft = lookup_in_test(root, &original).draft;
    let revision = letter_draft::head(root, &original).unwrap().unwrap();
    let reviewed = controlled_review(&draft, &revision).unwrap();
    FileRequest {
        anchor: letter_anchor(fixture, original),
        revision_id: serde_json::from_value(json!(revision)["id"].clone()).unwrap(),
        request_id: Uuid::new_v4(),
        review_digest: reviewed.review_digest,
    }
}

fn saved_file(root: &Path, request: &FileRequest) -> crate::career_documents::StoredDocument {
    let Some(FileStatus::Saved(file)) = file_claims::check(root, request).unwrap() else {
        panic!("expected the original file")
    };
    file
}

fn next_head(root: &Path, prior: &FileRequest) {
    let result = save_reply(
        root,
        letter_request(
            prior.anchor.clone(),
            Some(prior.revision_id),
            letter_wording(
                "I counted every crate.",
                "I checked the dispatch records.",
                "Sincerely",
            ),
        ),
    );
    assert_eq!(result["outcome"]["status"], "saved");
}

#[test]
fn the_current_head_admits_one_file_claim_on_each_owning_catalogue_and_keeps_earlier_rows() {
    tauri::async_runtime::block_on(async {
        for (panta, shape) in [(true, Catalogue::LetterDraft), (false, Catalogue::Authored)] {
            let data = tempfile::tempdir().unwrap();
            let root = data.path();
            let fixture = letter_fixture(root, panta).await;
            let draft_save = letter_input(&fixture);
            let saved = save_reply(root, draft_save);
            assert_eq!(saved["outcome"]["status"], "saved");
            if shape == Catalogue::LetterDraft {
                project_predecessor(root, shape);
            }
            let request = reviewed_head(root, &fixture);
            let before = store_bytes(root);
            let old = predecessor_rows(
                root,
                &[
                    "material_reviews",
                    "cv_drafts",
                    "cv_draft_revisions",
                    "cv_order_saves",
                    "cv_draft_file_claims",
                    "letter_draft_revisions",
                    "letter_draft_saves",
                ],
            );
            assert!(file_claims::check(root, &request).unwrap().is_none());
            let mut changed = request.clone();
            changed.review_digest = "0".repeat(64);
            assert!(matches!(
                file_claims::admit(root, &changed, controlled_review),
                Err(Error::RequestConflict)
            ));
            assert!(
                store_bytes(root) == before,
                "the passive or refused operation changed stored bytes"
            );
            assert!(matches!(
                file_claims::admit(root, &request, controlled_review).unwrap(),
                Admission::First
            ));
            assert_eq!(catalogue(root), Catalogue::AuthoredFiles);
            assert!(
                predecessor_rows(
                    root,
                    &[
                        "material_reviews",
                        "cv_drafts",
                        "cv_draft_revisions",
                        "cv_order_saves",
                        "cv_draft_file_claims",
                        "letter_draft_revisions",
                        "letter_draft_saves"
                    ]
                ) == old,
                "admission changed a predecessor row"
            );
            unchanged_adjacent(&before, root);
            let claimed = store_bytes(root);
            assert!(matches!(
                file_claims::check(root, &request).unwrap(),
                Some(FileStatus::Pending)
            ));
            assert!(matches!(
                file_claims::admit(root, &request, |_, _| panic!(
                    "replay rendered a new document"
                ))
                .unwrap(),
                Admission::Existing(FileStatus::Pending)
            ));
            assert!(matches!(
                file_claims::admit(root, &changed, controlled_review),
                Err(Error::RequestConflict)
            ));
            assert!(
                store_bytes(root) == claimed,
                "checking the claim changed stored bytes"
            );
            next_head(root, &request);
            let docs = fs::read(root.join("career-documents.sqlite3")).unwrap();
            assert!(
                docs == before["career-documents.sqlite3"],
                "admission changed Documents"
            );
            let retained_vacancy = root.join("goal-vacancies.sqlite3");
            fs::rename(&retained_vacancy, root.join("withdrawn-vacancies.sqlite3")).unwrap();
            let FileStatus::Saved(file) = file_claims::finish(root, &request).unwrap() else {
                panic!("missing settled file")
            };
            assert_eq!(saved_file(root, &request), file);
            assert!(!retained_vacancy.exists());
            let after = store_bytes(root);
            assert!(
                matches!(file_claims::finish(root,&request).unwrap(),FileStatus::Saved(again) if again == file)
            );
            assert!(store_bytes(root) == after, "replay changed stored bytes");
            assert_ne!(file.file_version_id, fixture.originals[0].1.file_version_id);
            let db = rusqlite::Connection::open_with_flags(
                root.join("career-documents.sqlite3"),
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .unwrap();
            let origin: (String,String) = db.query_row("SELECT review_operation,review_digest FROM document_origins WHERE version_id=?",[&file.file_version_id],|r| Ok((r.get(0)?,r.get(1)?))).unwrap();
            assert_eq!(
                origin,
                (
                    request.request_id.to_string(),
                    request.review_digest.clone()
                )
            );
        }
    });
}

#[test]
fn a_newer_draft_or_a_predecessor_without_any_letter_head_cannot_enable_file_claims() {
    tauri::async_runtime::block_on(async {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = letter_fixture(root, false).await;
        save_reply(root, letter_input(&fixture));
        let request = reviewed_head(root, &fixture);
        project_predecessor(root, Catalogue::LetterDraft);
        next_head(root, &request);
        let before = store_bytes(root);
        assert!(matches!(
            file_claims::admit(root, &request, controlled_review).unwrap(),
            Admission::Earlier(_)
        ));
        assert!(
            store_bytes(root) == before,
            "the passive or refused operation changed stored bytes"
        );
        assert_ne!(catalogue(root), Catalogue::AuthoredFiles);

        let other = tempfile::tempdir().unwrap();
        let profile = other.path();
        let other_fixture = letter_fixture(profile, true).await;
        let parent = cv_parent(profile, &other_fixture);
        let review = prepared_wording(profile, &parent, "I checked warehouse deliveries.");
        wording::stage(profile, approved_wording(&review)).unwrap();
        project_predecessor(profile, Catalogue::CvWording);
        let mut no_head = request.clone();
        no_head.anchor = letter_anchor(&other_fixture, other_fixture.originals[0].0.clone());
        let before = store_bytes(profile);
        assert!(matches!(
            file_claims::admit(profile, &no_head, |_, _| panic!(
                "missing head produced a review"
            )),
            Err(Error::ReviewUnavailable)
        ));
        assert_eq!(catalogue(profile), Catalogue::CvWording);
        assert!(
            store_bytes(profile) == before,
            "a missing letter head changed stored bytes"
        );
    });
}

/// Change only the device numbers, as a restart can on btrfs.
fn renumbered(recorded: &mut crate::store_file::Witness) {
    recorded.0.0 += 1;
    recorded.1.0 += 1;
}

fn unchanged(_: &mut crate::store_file::Witness) {}

#[test]
fn a_renumbered_disk_keeps_a_saved_letter_file_and_finishes_an_unfinished_save() {
    tauri::async_runtime::block_on(async {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = letter_fixture(root, false).await;
        assert_eq!(
            save_reply(root, letter_input(&fixture))["outcome"]["status"],
            "saved"
        );
        let request = reviewed_head(root, &fixture);
        assert!(matches!(
            file_claims::admit(root, &request, controlled_review).unwrap(),
            Admission::First
        ));

        // Admitted before the restart, executed after it.
        file_claims::rewrite_recorded_numbers(root, &request, renumbered, unchanged);
        assert!(matches!(
            file_claims::check(root, &request).unwrap(),
            Some(FileStatus::Pending)
        ));
        let FileStatus::Saved(file) = file_claims::finish(root, &request).unwrap() else {
            panic!("the unfinished save must finish");
        };
        assert_eq!(saved_file(root, &request), file);

        // A second restart, after the import.
        file_claims::rewrite_recorded_numbers(root, &request, renumbered, renumbered);
        let stored = store_bytes(root);
        assert_eq!(saved_file(root, &request), file);
        assert!(matches!(
            file_claims::finish(root, &request).unwrap(),
            FileStatus::Saved(same) if same == file
        ));
        assert!(matches!(
            file_claims::admit(root, &request, |_, _| panic!("replay rendered again")).unwrap(),
            Admission::Existing(FileStatus::Saved(same)) if same == file
        ));
        assert!(store_bytes(root) == stored, "a check rewrote a record");

        // The import committed and the restart came before its receipt.
        rusqlite::Connection::open(root.join(crate::campaign_materials::FILE))
            .unwrap()
            .execute("UPDATE letter_file_claims SET receipt=NULL", [])
            .unwrap();
        assert!(matches!(
            file_claims::finish(root, &request).unwrap(),
            FileStatus::Saved(same) if same == file
        ));
        assert_eq!(saved_file(root, &request), file);
    });
}

#[test]
fn a_renumbered_disk_still_refuses_another_inode_or_a_copied_store() {
    tauri::async_runtime::block_on(async {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = letter_fixture(root, false).await;
        assert_eq!(
            save_reply(root, letter_input(&fixture))["outcome"]["status"],
            "saved"
        );
        let request = reviewed_head(root, &fixture);
        file_claims::admit(root, &request, controlled_review).unwrap();
        file_claims::finish(root, &request).unwrap();
        file_claims::rewrite_recorded_numbers(root, &request, renumbered, renumbered);

        let database = root.join(crate::campaign_materials::FILE);
        let recorded = || -> (String, String) {
            rusqlite::Connection::open(&database)
                .unwrap()
                .query_row(
                    "SELECT frozen,binding_digest FROM letter_file_claims",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap()
        };
        let restore = |row: &(String, String)| {
            rusqlite::Connection::open(&database)
                .unwrap()
                .execute(
                    "UPDATE letter_file_claims SET frozen=?1,binding_digest=?2",
                    [&row.0, &row.1],
                )
                .unwrap();
        };
        let original = recorded();
        let other_inode: [fn(&mut crate::store_file::Witness); 2] =
            [|recorded| recorded.0.1 += 1, |recorded| recorded.1.1 += 1];
        for change in other_inode {
            file_claims::rewrite_recorded_numbers(root, &request, change, unchanged);
            assert!(file_claims::check(root, &request).is_err());
            restore(&original);
            saved_file(root, &request);
        }

        // Another profile's copy of this record speaks for none of its stores.
        let other = tempfile::tempdir().unwrap();
        for entry in std::fs::read_dir(root).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                std::fs::copy(entry.path(), other.path().join(entry.file_name())).unwrap();
            }
        }
        assert!(file_claims::check(other.path(), &request).is_err());

        for store in [
            crate::career_documents::FILE,
            crate::campaign_materials::FILE,
        ] {
            let path = root.join(store);
            let held = root.join("held-original");
            std::fs::rename(&path, &held).unwrap();
            std::fs::copy(&held, &path).unwrap();
            assert!(
                !matches!(
                    file_claims::check(root, &request),
                    Ok(Some(FileStatus::Saved(_)))
                ),
                "a copied {store} must stay refused"
            );
            std::fs::rename(&held, &path).unwrap();
            saved_file(root, &request);
        }

        for (column, changed) in [
            (
                "binding_digest",
                "'0000000000000000000000000000000000000000000000000000000000000000'",
            ),
            (
                "frozen",
                "json_set(frozen,'$.token','6a1f0f0e-6f0e-4f0e-9f0e-6a1f0f0e6f0e')",
            ),
            ("docx", "CAST(docx || x'00' AS BLOB)"),
        ] {
            let db = rusqlite::Connection::open(&database).unwrap();
            db.execute_batch(&format!(
                "SAVEPOINT original; DROP TABLE IF EXISTS temp.kept;
                 CREATE TEMP TABLE kept AS SELECT {column} AS value FROM letter_file_claims;
                 UPDATE letter_file_claims SET {column}={changed}; RELEASE original;"
            ))
            .unwrap();
            assert!(
                file_claims::check(root, &request).is_err(),
                "changed {column}"
            );
            db.execute_batch(&format!(
                "UPDATE letter_file_claims SET {column}=(SELECT value FROM temp.kept);"
            ))
            .unwrap();
            drop(db);
            saved_file(root, &request);
        }
    });
}

#[test]
fn competing_finishers_cannot_enter_the_importer_and_a_cold_reader_recovers_its_exact_committed_version()
 {
    tauri::async_runtime::block_on(async {
        for point in [
            "claimed-letter-before-import",
            "claimed-letter-after-import",
        ] {
            let data = tempfile::tempdir().unwrap();
            let root = data.path();
            let fixture = letter_fixture(root, false).await;
            save_reply(root, letter_input(&fixture));
            let request = reviewed_head(root, &fixture);
            assert!(matches!(
                file_claims::admit(root, &request, controlled_review).unwrap(),
                Admission::First
            ));
            save_fixture(root, "reviewed-letter-file.json", &request);
            let mut paused = PausedChild::start(root, "settle-authored-letter-file", point);
            let before = fs::read(root.join("career-documents.sqlite3")).unwrap();
            assert!(matches!(
                file_claims::finish(root, &request),
                Err(Error::StoreUnavailable)
            ));
            assert!(
                fs::read(root.join("career-documents.sqlite3")).unwrap() == before,
                "Documents changed during comparison"
            );
            if point == "claimed-letter-before-import" {
                assert!(matches!(
                    file_claims::check(root, &request).unwrap(),
                    Some(FileStatus::Uncertain)
                ));
                paused.release();
            } else {
                let imported = saved_file(root, &request);
                paused.process.kill().unwrap();
                paused.process.wait().unwrap();
                drop(paused);
                assert!(child(root, "settle-authored-letter-file").status.success());
                assert_eq!(saved_file(root, &request), imported);
                assert!(
                    fs::read(root.join("career-documents.sqlite3")).unwrap() == before,
                    "Documents changed during comparison"
                );
            }
            let file = saved_file(root, &request);
            let after = fs::read(root.join("career-documents.sqlite3")).unwrap();
            assert!(
                matches!(file_claims::finish(root,&request).unwrap(),FileStatus::Saved(again) if again == file)
            );
            assert!(
                fs::read(root.join("career-documents.sqlite3")).unwrap() == after,
                "replay changed Documents"
            );
        }
    });
}

#[test]
fn the_retired_pre_import_reservation_rejoins_the_other_actors_version_without_importing() {
    tauri::async_runtime::block_on(async {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = letter_fixture(root, true).await;
        save_reply(root, letter_input(&fixture));
        let request = reviewed_head(root, &fixture);
        assert!(matches!(
            file_claims::admit(root, &request, controlled_review).unwrap(),
            Admission::First
        ));
        save_fixture(root, "reviewed-letter-file.json", &request);
        let parked = PausedChild::start(
            root,
            "settle-authored-letter-file",
            "claimed-letter-reserved",
        );
        assert!(matches!(
            file_claims::check(root, &request).unwrap(),
            Some(FileStatus::Pending)
        ));
        assert!(child(root, "settle-authored-letter-file").status.success());
        let winner = saved_file(root, &request);
        let protected = fs::read(root.join("career-documents.sqlite3")).unwrap();
        parked.release();
        assert_eq!(saved_file(root, &request), winner);
        assert!(
            fs::read(root.join("career-documents.sqlite3")).unwrap() == protected,
            "retired actor changed Documents"
        );
    });
}

pub(in crate::campaign_materials::draft_order::tests) fn admit_controlled_file(root: &Path) {
    let request = load_fixture(root, "reviewed-letter-file.json");
    assert!(matches!(
        file_claims::admit(root, &request, controlled_review).unwrap(),
        Admission::First
    ));
}

#[test]
fn interrupted_file_admission_keeps_its_old_catalogue_rows_and_documents() {
    tauri::async_runtime::block_on(async {
        let predecessor = [
            "material_reviews",
            "cv_drafts",
            "cv_draft_revisions",
            "cv_order_saves",
            "cv_draft_file_claims",
            "letter_draft_revisions",
            "letter_draft_saves",
        ];
        for (stage, code) in [
            ("before-file-upgrade", 89),
            ("after-file-upgrade", 90),
            ("after-file-insert", 91),
        ] {
            let data = tempfile::tempdir().unwrap();
            let root = data.path();
            let fixture = letter_fixture(root, true).await;
            save_reply(root, letter_input(&fixture));
            project_predecessor(root, Catalogue::LetterDraft);
            let request = reviewed_head(root, &fixture);
            save_fixture(root, "reviewed-letter-file.json", &request);
            let old = predecessor_rows(root, &predecessor);
            let original = store_bytes(root);
            let stopped = child(root, stage);
            assert_eq!(
                stopped.status.code(),
                Some(code),
                "{}",
                String::from_utf8_lossy(&stopped.stderr)
            );
            let closed = store_bytes(root);
            let leaf = crate::campaign_materials::FILE;
            if stage == "before-file-upgrade" {
                assert!(
                    closed == original,
                    "an interruption before DDL changed stored bytes"
                );
            } else {
                let journal = &closed[&format!("{leaf}-journal")];
                assert!(
                    journal.len() > 512
                        && journal.starts_with(&[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7])
                );
                assert!(
                    closed[leaf] != original[leaf],
                    "expected the uncommitted changed main file"
                );
            }
            let copy = tempfile::tempdir().unwrap();
            for name in closed.keys() {
                fs::copy(root.join(name), copy.path().join(name)).unwrap();
            }
            {
                let db = Connection::open_with_flags(
                    copy.path().join(leaf),
                    rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                        | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
                )
                .unwrap();
                let integrity: String = db
                    .pragma_query_value(None, "integrity_check", |r| r.get(0))
                    .unwrap();
                assert_eq!(integrity, "ok");
            }
            assert_eq!(catalogue(copy.path()), Catalogue::LetterDraft);
            assert!(
                predecessor_rows(copy.path(), &predecessor) == old,
                "rollback changed a previous typed row"
            );
            assert!(file_claims::check(copy.path(), &request).unwrap().is_none());
            unchanged_adjacent(&original, copy.path());
            assert!(matches!(
                file_claims::admit(copy.path(), &request, controlled_review).unwrap(),
                Admission::First
            ));
            assert!(matches!(
                file_claims::check(copy.path(), &request).unwrap(),
                Some(FileStatus::Pending)
            ));
            assert!(
                predecessor_rows(copy.path(), &predecessor) == old,
                "deliberate admission changed a previous typed row"
            );
            unchanged_adjacent(&original, copy.path());
            assert!(
                store_bytes(root) == closed,
                "copy recovery changed the interrupted original"
            );
            // Opening the original ends the stopped save and admits nothing.
            assert!(file_claims::check(root, &request).unwrap().is_none());
            assert!(!root.join(format!("{leaf}-journal")).exists());
            assert!(
                predecessor_rows(root, &predecessor) == old,
                "rollback changed a previous typed row of the original"
            );
        }
    });
}

fn original_profile_paths() -> (std::path::PathBuf, std::path::PathBuf) {
    let output = std::path::PathBuf::from(std::env::var_os("KAREERO_LETTER_FILE_WORK").unwrap());
    (output.join("profile"), output)
}

fn original_file_input(root: &Path) -> FileRequest {
    let native_history = std::env::var_os("KAREERO_LETTER_FILE_HISTORY").unwrap();
    let history: Value = serde_json::from_slice(&fs::read(native_history).unwrap()).unwrap();
    let earlier = history["originals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|review| review["active"]["draftRevision"].is_object())
        .unwrap();
    let anchor: standalone_letter::ActiveAnchor =
        serde_json::from_value(earlier["anchor"].clone()).unwrap();
    assert_eq!(
        json!(standalone_letter::read_active(root, anchor.clone()).unwrap()),
        earlier["active"]
    );
    let selected = letter_draft::head(root, &anchor.original).unwrap().unwrap();
    assert_eq!(json!(selected), earlier["active"]["draftRevision"]);
    let retained = lookup_in_test(root, &anchor.original);
    let planned = controlled_review(&retained.draft, &selected).unwrap();
    FileRequest {
        anchor,
        request_id: Uuid::new_v4(),
        revision_id: serde_json::from_value(json!(selected)["id"].clone()).unwrap(),
        review_digest: planned.review_digest,
    }
}

#[test]
#[ignore = "requires a closed historical producer and an isolated writable copy"]
fn first_native_file_claim_keeps_the_genuine_draft_and_original_document_versions() {
    let (root, work) = original_profile_paths();
    let before = store_bytes(&root);
    let request = original_file_input(&root);
    let predecessor = catalogue(&root);
    assert!(matches!(
        predecessor,
        Catalogue::LetterDraft | Catalogue::Authored
    ));
    let mut tables = vec![
        "material_reviews",
        "cv_drafts",
        "cv_draft_revisions",
        "cv_order_saves",
        "cv_draft_file_claims",
        "letter_draft_revisions",
        "letter_draft_saves",
    ];
    if predecessor.has_cv_wording() {
        tables.push("cv_wording_saves");
    }
    let previous = predecessor_rows(&root, &tables);
    assert!(file_claims::check(&root, &request).unwrap().is_none());
    assert!(
        store_bytes(&root) == before,
        "passive initial lookup changed original state"
    );
    assert!(matches!(
        file_claims::admit(&root, &request, controlled_review).unwrap(),
        Admission::First
    ));
    assert!(matches!(
        file_claims::check(&root, &request).unwrap(),
        Some(FileStatus::Pending)
    ));
    assert_eq!(catalogue(&root), Catalogue::AuthoredFiles);
    assert!(
        predecessor_rows(&root, &tables) == previous,
        "file admission changed a preceding typed row"
    );
    unchanged_adjacent(&before, &root);
    fs::write(
        work.join("file-admission.json"),
        json!({"processId":std::process::id(),"request":request}).to_string(),
    )
    .unwrap();
}

#[test]
#[ignore = "requires the original freshly admitted claim"]
fn a_fresh_process_finishes_the_exact_frozen_document_for_the_original_request() {
    let (root, work) = original_profile_paths();
    let event: Value =
        serde_json::from_slice(&fs::read(work.join("file-admission.json")).unwrap()).unwrap();
    let request: FileRequest = serde_json::from_value(event["request"].clone()).unwrap();
    assert!(matches!(
        file_claims::check(&root, &request).unwrap(),
        Some(FileStatus::Pending)
    ));
    let FileStatus::Saved(file) = file_claims::finish(&root, &request).unwrap() else {
        panic!("missing exact document");
    };
    let before = store_bytes(&root);
    assert_eq!(saved_file(&root, &request), file);
    assert!(
        matches!(file_claims::finish(&root,&request).unwrap(),FileStatus::Saved(replay) if replay == file)
    );
    assert!(
        store_bytes(&root) == before,
        "exact replay changed the closed document"
    );
    fs::write(
        work.join("file-settled.json"),
        json!({"processId":std::process::id(),"origin":request.origin(),"file":file}).to_string(),
    )
    .unwrap();
}

#[test]
#[ignore = "requires the closed original settled file"]
fn a_cold_check_rejoins_the_native_generated_origin_version_and_exact_bytes() {
    let (root, work) = original_profile_paths();
    let before = store_bytes(&root);
    let admission: Value =
        serde_json::from_slice(&fs::read(work.join("file-admission.json")).unwrap()).unwrap();
    let settled: Value =
        serde_json::from_slice(&fs::read(work.join("file-settled.json")).unwrap()).unwrap();
    let request: FileRequest = serde_json::from_value(admission["request"].clone()).unwrap();
    assert_eq!(json!(request.origin()), settled["origin"]);
    assert_eq!(json!(saved_file(&root, &request)), settled["file"]);
    assert!(matches!(
        file_claims::admit(&root, &request, |_, _| panic!("replay rendered a file")).unwrap(),
        Admission::Existing(FileStatus::Saved(_))
    ));
    assert!(
        store_bytes(&root) == before,
        "cold read changed stored state"
    );
    fs::write(
        work.join("file-cold.json"),
        json!({"processId":std::process::id(),"file":settled["file"],"origin":settled["origin"]})
            .to_string(),
    )
    .unwrap();
}

#[cfg(target_os = "linux")]
mod guarded_admission {
    use super::*;
    use crate::career_documents::{DocumentStore, inspect};
    use crate::store_file::StoreFile;
    use std::cell::Cell;

    async fn review_without_a_documents_store(root: &Path) -> FileRequest {
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let material = material(
            &adoption,
            Kind::Letter,
            vec![fact(root, "Counted the outgoing crates.")],
        );
        let original = Reviews::default().review(root, material).unwrap();
        let anchor: standalone_letter::ActiveAnchor = serde_json::from_value(json!({
            "vacancy": {"kind":"campaign", "campaignId":original.draft.request.campaign_id.unwrap()},
            "assessment":adoption.assessment, "selection":adoption.selection, "original":original.operation,
        })).unwrap();
        let saved = save_reply(
            root,
            letter_request(
                anchor.clone(),
                None,
                letter_wording(
                    "I counted outgoing goods.",
                    "I enjoy working with records.",
                    "",
                ),
            ),
        );
        let revision = letter_draft::head(root, &anchor.original).unwrap().unwrap();
        let prepared = controlled_review(&original.draft, &revision).unwrap();
        assert!(DocumentStore::new(root).identity().unwrap().is_none());
        FileRequest {
            anchor,
            revision_id: letter_revision(&saved),
            request_id: Uuid::new_v4(),
            review_digest: prepared.review_digest,
        }
    }

    #[test]
    fn original_witnesses_are_checked_before_migration_and_at_commit_and_existing_claims_replay_passively()
     {
        tauri::async_runtime::block_on(async {
            for has_documents in [false, true] {
                let profile = tempfile::tempdir().unwrap();
                let root = profile.path();
                let request = if has_documents {
                    let fixture = letter_fixture(root, true).await;
                    save_reply(root, letter_input(&fixture));
                    reviewed_head(root, &fixture)
                } else {
                    review_without_a_documents_store(root).await
                };
                project_predecessor(root, Catalogue::LetterDraft);
                let materials = StoreFile::bind(root, crate::campaign_materials::FILE, true)
                    .unwrap()
                    .witness()
                    .unwrap();
                let documents = DocumentStore::new(root).identity().unwrap();
                assert_eq!(documents.is_some(), has_documents);
                let journal = root.join(format!("{}-journal", crate::campaign_materials::FILE));
                let predecessor = store_bytes(root);
                for denied_call in [1, 2] {
                    let calls = Cell::new(0);
                    let result = file_claims::admit_guarded(
                        root,
                        &request,
                        controlled_review,
                        |actual, destination| {
                            calls.set(calls.get() + 1);
                            assert_eq!((actual, destination), (materials, documents));
                            assert_eq!(journal.exists(), calls.get() == 2);
                            if calls.get() == denied_call {
                                Err(Error::StaleEvidence)
                            } else {
                                Ok(())
                            }
                        },
                    );
                    assert!(matches!(result, Err(Error::StaleEvidence)));
                    assert_eq!(calls.get(), denied_call);
                    assert_eq!(catalogue(root), Catalogue::LetterDraft);
                    assert!(file_claims::check(root, &request).unwrap().is_none());
                    assert!(
                        store_bytes(root) == predecessor,
                        "rejected guard changed the original profile"
                    );
                }
                let calls = Cell::new(0);
                assert!(matches!(
                    file_claims::admit_guarded(
                        root,
                        &request,
                        controlled_review,
                        |actual, destination| {
                            calls.set(calls.get() + 1);
                            assert_eq!((actual, destination), (materials, documents));
                            assert_eq!(journal.exists(), calls.get() == 2);
                            Ok(())
                        }
                    )
                    .unwrap(),
                    Admission::First
                ));
                assert_eq!(calls.get(), 2);
                assert_eq!(catalogue(root), Catalogue::AuthoredFiles);
                let committed = store_bytes(root);
                assert!(matches!(
                    file_claims::admit_guarded(
                        root,
                        &request,
                        |_, _| panic!("an existing claim prepared another document"),
                        |_, _| panic!("an existing claim required the expired presentation")
                    )
                    .unwrap(),
                    Admission::Existing(FileStatus::Pending)
                ));
                assert!(
                    store_bytes(root) == committed,
                    "exact accepted claim replay changed the profile"
                );
            }
        });
    }

    #[cfg(unix)]
    #[test]
    fn the_materials_writer_reserves_both_presentation_checks_until_rollback_or_commit() {
        use crate::career_document_db::tests::assert_writer_reservation;

        tauri::async_runtime::block_on(async {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let fixture = letter_fixture(root, true).await;
            save_reply(root, letter_input(&fixture));
            let request = reviewed_head(root, &fixture);
            project_predecessor(root, Catalogue::LetterDraft);

            let materials = root.join(crate::campaign_materials::FILE);
            let original = store_bytes(root);
            for accept_final_check in [false, true] {
                let checks = Cell::new(0);
                let admission = file_claims::admit_guarded(
                    root,
                    &request,
                    |draft, revision| {
                        let prepared = controlled_review(draft, revision)?;
                        assert_writer_reservation(&materials, true);
                        Ok(prepared)
                    },
                    |_, _| {
                        checks.set(checks.get() + 1);
                        assert_writer_reservation(&materials, true);
                        if checks.get() == 2 && !accept_final_check {
                            return Err(Error::StaleEvidence);
                        }
                        Ok(())
                    },
                );
                assert_eq!(checks.get(), 2);
                assert_writer_reservation(&materials, false);
                if accept_final_check {
                    assert!(matches!(admission, Ok(Admission::First)));
                    assert_eq!(catalogue(root), Catalogue::AuthoredFiles);
                    assert!(matches!(
                        file_claims::check(root, &request),
                        Ok(Some(FileStatus::Pending))
                    ));
                } else {
                    assert!(matches!(admission, Err(Error::StaleEvidence)));
                    assert_eq!(catalogue(root), Catalogue::LetterDraft);
                    assert!(file_claims::check(root, &request).unwrap().is_none());
                    assert!(
                        store_bytes(root) == original,
                        "declining the final review changed the predecessor"
                    );
                }
            }
        });
    }

    #[test]
    fn a_new_documents_destination_after_clean_absence_rolls_back_the_first_file_claim() {
        tauri::async_runtime::block_on(async {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let request = review_without_a_documents_store(root).await;
            project_predecessor(root, Catalogue::LetterDraft);
            let name = crate::campaign_materials::FILE;
            let before = fs::read(root.join(name)).unwrap();
            let calls = Cell::new(0);
            let result =
                file_claims::admit_guarded(root, &request, controlled_review, |_, documents| {
                    assert!(documents.is_none());
                    calls.set(calls.get() + 1);
                    let inspected =
                        inspect("Delivery notes.txt", b"Counted twelve crates.".to_vec()).unwrap();
                    DocumentStore::new(root)
                        .import(
                            &inspected,
                            &inspected.metadata().token,
                            &inspected.metadata().content_digest,
                            "narrative",
                            None,
                            &Uuid::new_v4().to_string(),
                        )
                        .unwrap();
                    Ok(())
                });
            assert!(matches!(result, Err(Error::StaleEvidence)));
            assert_eq!(calls.get(), 1);
            assert!(DocumentStore::new(root).identity().unwrap().is_some());
            assert!(file_claims::check(root, &request).unwrap().is_none());
            assert_eq!(catalogue(root), Catalogue::LetterDraft);
            assert!(
                fs::read(root.join(name)).unwrap() == before,
                "the failed admission altered Materials"
            );
        });
    }

    #[test]
    fn an_earlier_review_reports_the_current_head_without_consulting_the_presentation() {
        tauri::async_runtime::block_on(async {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let fixture = letter_fixture(root, false).await;
            save_reply(root, letter_input(&fixture));
            let reviewed = reviewed_head(root, &fixture);
            next_head(root, &reviewed);
            let before = store_bytes(root);
            let current = letter_draft::head(root, &reviewed.anchor.original)
                .unwrap()
                .unwrap();
            let result = file_claims::admit_guarded(root, &reviewed, controlled_review, |_, _| {
                panic!("an earlier review attempted first admission")
            })
            .unwrap();
            assert!(matches!(result, Admission::Earlier(head) if head == current));
            assert!(file_claims::check(root, &reviewed).unwrap().is_none());
            assert!(
                store_bytes(root) == before,
                "an earlier review changed the profile"
            );
        });
    }
}

/// The reviewed save of an edited letter whose original holds contact details.
const DETAILED_SAVE: &str = "detailed-letter-save.json";

/// Saves that letter, when the folder was prepared for one.
pub(in crate::campaign_materials::draft_order::tests) fn save_detailed_letter(root: &Path) -> bool {
    if !root.join(DETAILED_SAVE).is_file() {
        return false;
    }
    crate::campaign_materials::letter_draft::file::save(root, load_fixture(root, DETAILED_SAVE))
        .unwrap();
    true
}

#[test]
fn an_edited_letter_with_contact_details_survives_a_stop_at_each_point_of_its_save() {
    use crate::campaign_materials::letter_draft::{
        file,
        tests::{
            reviewed_file::{details, signed_lines},
            wording,
        },
    };
    for point in [
        "after-file-insert",
        "claimed-letter-reserved",
        "claimed-letter-before-import",
        "claimed-letter-after-import",
    ] {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
        let mut application = fixture.request.clone();
        application.operation_id = Some(Uuid::new_v4());
        let reviews = Reviews::default();
        let original = reviews
            .review_at_commit(root, application, Some(&details()), crate::campaign::now)
            .unwrap()
            .operation;
        reviews.present(root, &original).unwrap();
        reviews.save(root, &original).unwrap();
        let anchor = letter_anchor(&fixture, original);
        let edited = save_reply(
            root,
            letter_request(
                anchor.clone(),
                None,
                wording("My own opening", "", "Yours,"),
            ),
        );
        let selected = json!({"anchor": anchor, "revisionId": edited["outcome"]["revision"]["id"]});
        let ready =
            json!(file::review(root, serde_json::from_value(selected.clone()).unwrap()).unwrap());
        let input = json!({"review": selected, "requestId": Uuid::new_v4(),
            "reviewDigest": ready["file"]["reviewDigest"]});
        let read = || serde_json::from_value::<file::FileSaveInput>(input.clone()).unwrap();
        save_fixture(root, DETAILED_SAVE, &input);

        if point == "after-file-insert" {
            assert_eq!(child(root, point).status.code(), Some(91), "{point}");
        } else {
            let mut paused = PausedChild::start(root, "save-detailed-letter", point);
            paused.process.kill().unwrap();
            paused.process.wait().unwrap();
        }

        let found = json!(file::check(root, read()).unwrap());
        assert_eq!(found["file"], ready["file"], "{point}");
        let saved = match point {
            "after-file-insert" => {
                assert_eq!(found["status"], "not_observed", "{point}");
                json!(file::save(root, read()).unwrap())
            }
            "claimed-letter-reserved" => {
                assert_eq!(found["status"], "pending", "{point}");
                json!(file::finish(root, read()).unwrap())
            }
            // The import had started, so nothing may start a second one.
            "claimed-letter-before-import" => {
                assert_eq!(found["status"], "uncertain", "{point}");
                let documents = fs::read(root.join(crate::career_documents::FILE)).unwrap();
                for again in [file::finish(root, read()), file::save(root, read())] {
                    let again = json!(again.unwrap());
                    assert_eq!(again["status"], "uncertain", "{point}");
                    assert_eq!(again["file"], ready["file"], "{point}");
                }
                assert!(
                    fs::read(root.join(crate::career_documents::FILE)).unwrap() == documents,
                    "a second import changed Documents"
                );
                continue;
            }
            _ => {
                assert_eq!(found["status"], "saved", "{point}");
                json!(file::finish(root, read()).unwrap())
            }
        };
        assert_eq!(saved["status"], "saved", "{point}");
        assert_eq!(saved["file"], ready["file"], "{point}");
        let lines = signed_lines(root, &saved["document"]);
        assert_eq!(lines[1], "My own opening", "{point}");
        assert_eq!(json!(file::check(root, read()).unwrap()), saved, "{point}");
    }
}
