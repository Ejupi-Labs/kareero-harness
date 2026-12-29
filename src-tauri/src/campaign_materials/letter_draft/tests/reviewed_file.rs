use super::*;

#[test]
fn separate_file_review_reads_the_saved_revision_and_preserves_every_original_store() {
    for panta in [false, true] {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = tauri::async_runtime::block_on(letter_fixture(root, panta));
        let original = fixture.originals[0].0.clone();
        let anchor = anchor(&fixture, original);
        let first = saved(
            save(
                root,
                request(
                    anchor.clone(),
                    None,
                    wording(
                        "Opening & <literal>\n\nSecond line",
                        "My reason.",
                        "Closing.",
                    ),
                ),
            )
            .unwrap(),
        );
        let input =
            |id| serde_json::from_value(json!({ "anchor": anchor, "revisionId": id })).unwrap();
        let present = |id| serde_json::to_value(file::review(root, input(id)).unwrap()).unwrap();
        let frozen = store_bytes(root);
        let ready = present(first.id);
        assert_eq!(ready["status"], "current");
        assert_eq!(ready["canSave"], false);
        let file = &ready["file"];
        assert_eq!(file["contents"]["revision"], json!(first));
        assert_eq!(file["contents"]["facts"], json!(fixture.request.facts));
        assert_eq!(
            file["contents"]["narrative"],
            json!(fixture.request.narrative)
        );
        assert_eq!(file["filename"], "Cover letter.docx");
        assert_eq!(present(first.id), ready);
        assert_eq!(store_bytes(root), frozen);
        let second = saved(
            save(
                root,
                request(
                    anchor.clone(),
                    Some(first.id),
                    wording("A later opening", "", ""),
                ),
            )
            .unwrap(),
        );
        let advanced = store_bytes(root);
        let earlier = present(first.id);
        assert_eq!(earlier["status"], "earlier");
        assert_eq!(earlier["file"], *file);
        assert_eq!(earlier["current"], json!(second));
        let next = present(second.id);
        assert_eq!(next["status"], "current");
        assert_ne!(next["file"]["reviewDigest"], file["reviewDigest"]);
        assert_eq!(store_bytes(root), advanced);
        fs::rename(
            root.join("goal-vacancies.sqlite3"),
            root.join("held-source.sqlite3"),
        )
        .unwrap();
        let retained = store_bytes(root);
        let held = present(first.id);
        assert_eq!(held["status"], "held");
        assert_eq!(held["file"], *file);
        assert_eq!(store_bytes(root), retained);
        let mut crossed = json!({ "anchor": anchor, "revisionId": first.id });
        crossed["anchor"]["assessment"] = json!(Uuid::new_v4());
        assert!(file::review(root, serde_json::from_value(crossed).unwrap()).is_err());
    }
}

#[test]
fn file_operation_resolves_the_same_reviewed_contents_after_a_later_draft_and_source_loss() {
    for panta in [false, true] {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = tauri::async_runtime::block_on(letter_fixture(root, panta));
        let anchor = anchor(&fixture, fixture.originals[0].0.clone());
        let first = saved(
            save(
                root,
                request(anchor.clone(), None, wording("My original opening", "", "")),
            )
            .unwrap(),
        );
        let selected = json!({ "anchor": anchor, "revisionId": first.id });
        let result = serde_json::to_value(
            file::review(root, serde_json::from_value(selected.clone()).unwrap()).unwrap(),
        )
        .unwrap();
        let file = &result["file"];
        let intent = json!({ "review": selected, "requestId": Uuid::new_v4(), "reviewDigest": file["reviewDigest"] });
        let resolve = |value| {
            let input: file::FileSaveInput = serde_json::from_value(value).unwrap();
            input
                .reviewed_file(root)
                .map(|value| serde_json::to_value(value).unwrap())
        };
        let later = saved(
            save(
                root,
                request(
                    anchor.clone(),
                    Some(first.id),
                    wording("", "A later reason", ""),
                ),
            )
            .unwrap(),
        );
        fs::rename(
            root.join("goal-vacancies.sqlite3"),
            root.join("held-source.sqlite3"),
        )
        .unwrap();
        let unchanged = store_bytes(root);
        assert_eq!(resolve(intent.clone()).unwrap(), *file);
        for (field, replacement) in [
            ("requestId", json!(Uuid::nil())),
            ("reviewDigest", json!("ab".repeat(32))),
            (
                "review",
                json!({ "anchor": anchor, "revisionId": later.id }),
            ),
        ] {
            let mut crossed = intent.clone();
            crossed[field] = replacement;
            assert!(resolve(crossed).is_err());
        }
        let mut injected = intent;
        injected["bytes"] = json!([1]);
        assert!(serde_json::from_value::<file::FileSaveInput>(injected).is_err());
        assert_eq!(store_bytes(root), unchanged);
    }
}

fn count_documents(root: &Path) -> usize {
    crate::career_documents::DocumentStore::new(root)
        .list_documents(None)
        .unwrap()
        .documents
        .len()
}

fn check_saved_document(root: &Path, result: &serde_json::Value, revision: &Revision, case: &str) {
    use crate::career_documents::{DocumentMember, DocumentOrigin, DocumentStore};
    use sha2::{Digest, Sha256};
    use std::io::{Cursor, Read};

    assert_eq!(result["status"], "saved");
    let file = &result["file"];
    let receipt = &result["document"];
    assert_eq!(file["contents"]["revision"], json!(revision));
    assert_eq!(
        result["origin"],
        json!({ "operationId": result["requestId"], "reviewDigest": file["reviewDigest"] })
    );
    assert_eq!(receipt["filename"], file["filename"]);
    assert_eq!(receipt["byteLength"], file["byteLength"]);
    assert_eq!(receipt["contentDigest"], file["contentDigest"]);
    assert_eq!(receipt["format"], "docx");
    let store = DocumentStore::new(root);
    let member = store
        .read_verified_members(&[DocumentMember {
            file_version_id: receipt["fileVersionId"].as_str().unwrap().into(),
            filename: receipt["filename"].as_str().unwrap().into(),
            content_digest: receipt["contentDigest"].as_str().unwrap().into(),
        }])
        .unwrap()
        .pop()
        .unwrap();
    let expected_origin = DocumentOrigin::Generated {
        review_operation: result["requestId"].as_str().unwrap().into(),
        review_digest: file["reviewDigest"].as_str().unwrap().into(),
    };
    assert_eq!(member.origin, expected_origin);
    // An edited generic letter remains one that Kareero can send.
    assert!(!crate::campaign_materials::is_personal_letter_document(
        root,
        &member.member.file_version_id,
        &member.member.content_digest
    ));
    assert_eq!(
        member.bytes.len() as u64,
        file["byteLength"].as_u64().unwrap()
    );
    assert_eq!(
        format!("{:x}", Sha256::digest(&member.bytes)),
        file["contentDigest"].as_str().unwrap()
    );
    let mut archive = zip::ZipArchive::new(Cursor::new(&member.bytes)).unwrap();
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let actual: Vec<_> = xml
        .split("<w:t xml:space=\"preserve\">")
        .skip(1)
        .map(|part| {
            part.split_once("</w:t>")
                .unwrap()
                .0
                .replace("&gt;", ">")
                .replace("&lt;", "<")
                .replace("&amp;", "&")
        })
        .collect();
    let contents = &file["contents"];
    let mut expected = vec![contents["title"].as_str().unwrap().to_owned()];
    let mut append = |text: &str| {
        if !text.is_empty() {
            expected.extend(text.split('\n').map(str::to_owned));
        }
    };
    append(&revision.wording.opening);
    append(&revision.wording.motivation);
    if let Some(excerpt) = contents["narrative"]["excerpt"].as_str() {
        append(excerpt);
    }
    for fact in contents["facts"].as_array().unwrap() {
        append(fact["wording"].as_str().unwrap());
    }
    append(&revision.wording.closing);
    assert_eq!(actual, expected);
    if let Some(output) = std::env::var_os("KAREERO_AUTHORED_LETTER_TEST_OUTPUT") {
        let directory = Path::new(&output).join(case);
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join("reviewed-letter.docx"), &member.bytes).unwrap();
        fs::write(
            directory.join("receipt.json"),
            serde_json::to_vec_pretty(result).unwrap(),
        )
        .unwrap();
    }
}

#[test]
fn current_head_and_original_file_claim_each_win_before_the_other_and_only_the_frozen_letter_is_imported()
 {
    use std::cell::RefCell;
    for (panta, head_wins, lose_source, case) in [
        (false, true, false, "head-first-campaign"),
        (true, true, false, "head-first-panta"),
        (false, false, true, "claim-first-campaign-withdrawn"),
        (true, false, false, "claim-first-panta-current"),
    ] {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = tauri::async_runtime::block_on(letter_fixture(root, panta));
        let original = fixture.originals[0].0.clone();
        let anchor = anchor(&fixture, original);
        let first = saved(
            save(
                root,
                request(
                    anchor.clone(),
                    None,
                    wording(
                        "Opening & <literal>\n\nSecond line",
                        "My reason.",
                        "Closing.",
                    ),
                ),
            )
            .unwrap(),
        );
        let present = |revision: &Revision| {
            serde_json::to_value(
                file::review(
                    root,
                    serde_json::from_value(json!({ "anchor": anchor, "revisionId": revision.id }))
                        .unwrap(),
                )
                .unwrap(),
            )
            .unwrap()
        };
        let ready = present(&first);
        let request_id = Uuid::new_v4();
        let input = |ready: &serde_json::Value, id: Uuid| {
            serde_json::from_value(json!({
            "review": ready["file"]["input"], "reviewDigest": ready["file"]["reviewDigest"], "requestId": id,
        })).unwrap()
        };
        let documents_before = count_documents(root);
        let next = || {
            saved(
                save(
                    root,
                    request(
                        anchor.clone(),
                        Some(first.id),
                        wording("A later opening", "", ""),
                    ),
                )
                .unwrap(),
            )
        };
        let advanced = RefCell::new(None);
        let newer = RefCell::new(None);
        let result = file::save_with_hooks(
            root,
            input(&ready, request_id),
            || {
                if head_wins {
                    newer.replace(Some(next()));
                    advanced.replace(Some(store_bytes(root)));
                }
            },
            || {
                assert!(!head_wins);
                assert_eq!(count_documents(root), documents_before);
                let check_claim = |id| {
                    serde_json::to_value(file::check(root, input(&ready, id)).unwrap()).unwrap()
                };
                let pending = check_claim(request_id);
                assert_eq!(pending["status"], "pending");
                assert_eq!(pending["canFinish"], true);
                let frozen = store_bytes(root);
                let delayed =
                    serde_json::to_value(file::save(root, input(&ready, request_id)).unwrap())
                        .unwrap();
                assert_eq!(delayed["status"], "pending");
                assert_eq!(delayed["canFinish"], false);
                assert_eq!(count_documents(root), documents_before);
                assert_eq!(store_bytes(root), frozen);
                let fresh_head = next();
                assert_eq!(present(&fresh_head)["status"], "current");
                if lose_source {
                    fs::rename(
                        root.join("goal-vacancies.sqlite3"),
                        root.join("held-source.sqlite3"),
                    )
                    .unwrap();
                    assert_eq!(present(&first)["status"], "held");
                } else {
                    assert_eq!(present(&first)["status"], "earlier");
                }
                let frozen = store_bytes(root);
                let recorded =
                    serde_json::to_value(file::save(root, input(&ready, request_id)).unwrap())
                        .unwrap();
                assert_eq!(recorded["status"], "pending");
                assert_eq!(recorded["requestId"], json!(request_id));
                assert_eq!(store_bytes(root), frozen);
                if lose_source {
                    let recovered = serde_json::to_value(
                        file::finish(root, input(&ready, request_id)).unwrap(),
                    )
                    .unwrap();
                    check_saved_document(
                        root,
                        &recovered,
                        &first,
                        "deliberately-finished-original-file",
                    );
                    assert_eq!(count_documents(root), documents_before + 1);
                }
                newer.replace(Some(fresh_head));
            },
        )
        .unwrap();
        let result = serde_json::to_value(result).unwrap();
        let winner = newer.into_inner().unwrap();
        let (receipt, id, reviewed, revision) = if head_wins {
            assert_eq!(result["status"], "earlier");
            assert_eq!(result["file"], ready["file"]);
            assert_eq!(result["current"], json!(winner));
            assert_eq!(store_bytes(root), advanced.into_inner().unwrap());
            assert_eq!(count_documents(root), documents_before);
            let new_file = present(&winner);
            let new_id = Uuid::new_v4();
            let saved =
                serde_json::to_value(file::save(root, input(&new_file, new_id)).unwrap()).unwrap();
            (saved, new_id, new_file, winner)
        } else {
            (result, request_id, ready, first)
        };
        check_saved_document(root, &receipt, &revision, case);
        assert_eq!(count_documents(root), documents_before + 1);
        let frozen = store_bytes(root);
        let repeated =
            serde_json::to_value(file::save(root, input(&reviewed, id)).unwrap()).unwrap();
        assert_eq!(repeated, receipt);
        let mut crossed = reviewed.clone();
        crossed["file"]["reviewDigest"] = json!("f".repeat(64));
        assert!(file::save(root, input(&crossed, id)).is_err());
        assert_eq!(store_bytes(root), frozen);
    }
}

#[test]
fn passive_file_eligibility_recognizes_each_owning_catalogue_and_preserves_every_store() {
    use crate::campaign_materials::{
        draft_order::tests::project_predecessor, storage_schema::Catalogue,
    };
    for panta in [false, true] {
        for catalogue in [
            Catalogue::LetterDraft,
            Catalogue::Authored,
            Catalogue::AuthoredFiles,
        ] {
            let data = tempfile::tempdir().unwrap();
            let root = data.path();
            let fixture = tauri::async_runtime::block_on(letter_fixture(root, panta));
            let original = fixture.originals[0].0.clone();
            let anchor = anchor(&fixture, original);
            let revision = saved(
                save(
                    root,
                    request(anchor.clone(), None, wording("My exact file", "", "")),
                )
                .unwrap(),
            );
            let input = || {
                serde_json::from_value(json!({ "anchor": anchor, "revisionId": revision.id }))
                    .unwrap()
            };
            if catalogue == Catalogue::LetterDraft {
                project_predecessor(root, catalogue);
            } else if catalogue == Catalogue::AuthoredFiles {
                let prior = serde_json::to_value(file::review(root, input()).unwrap()).unwrap();
                let request = serde_json::from_value(
                    json!({ "review": prior["file"]["input"], "requestId": Uuid::new_v4(),
                    "reviewDigest": prior["file"]["reviewDigest"] }),
                )
                .unwrap();
                assert_eq!(
                    serde_json::to_value(file::save(root, request).unwrap()).unwrap()["status"],
                    "saved"
                );
            }
            let before = store_bytes(root);
            let seen = file::RetainedReview::read(root, input())
                .unwrap()
                .qualify(root);
            let seen = serde_json::to_value(seen).unwrap();
            assert_eq!(seen["status"], "current");
            assert_eq!(seen["canSave"], true, "{panta} {catalogue:?}");
            let ordinary = serde_json::to_value(file::review(root, input()).unwrap()).unwrap();
            assert_eq!(ordinary["file"], seen["file"]);
            assert_eq!(ordinary["canSave"], false);
            assert!(
                before == store_bytes(root),
                "passive review changed {catalogue:?}"
            );
        }
    }
}

#[test]
fn passive_file_eligibility_rejects_replaced_materials_documents_and_profile_even_with_identical_rows()
 {
    use crate::{campaign_materials::FILE, store_file::StoreFile};

    let faults = [
        "materials",
        "documents",
        "distinct profile",
        "head",
        "source",
    ];
    // Windows can refuse an ancestor rename while the original child file is held.
    #[cfg(not(windows))]
    let faults = faults.into_iter().chain(["same-path profile"]);
    for fault in faults {
        let data = tempfile::tempdir().unwrap();
        let root = data.path().join("profile");
        fs::create_dir(&root).unwrap();
        let fixture = tauri::async_runtime::block_on(letter_fixture(&root, false));
        let anchor = anchor(&fixture, fixture.originals[0].0.clone());
        let revision = saved(
            save(
                &root,
                request(anchor.clone(), None, wording("My original file", "", "")),
            )
            .unwrap(),
        );
        let input = || {
            serde_json::from_value(json!({ "anchor": anchor, "revisionId": revision.id })).unwrap()
        };
        let prepared = file::RetainedReview::read(&root, input()).unwrap();
        let held = data.path().join("held");
        let mut current_root = root.as_path();
        match fault {
            "distinct profile" | "same-path profile" => {
                let (original, replacement) = if fault == "same-path profile" {
                    fs::rename(&root, &held).unwrap();
                    (&held, &root)
                } else {
                    (&root, &held)
                };
                fs::create_dir(replacement).unwrap();
                for entry in fs::read_dir(original).unwrap() {
                    let entry = entry.unwrap();
                    fs::copy(entry.path(), replacement.join(entry.file_name())).unwrap();
                }
                let copied = store_bytes(original);
                assert_eq!(store_bytes(replacement), copied);
                for leaf in [FILE, "career-documents.sqlite3"] {
                    let witness = |profile: &Path| {
                        StoreFile::bind(profile, leaf, true)
                            .unwrap()
                            .witness()
                            .unwrap()
                    };
                    let original_witness = witness(original);
                    let replacement_witness = witness(replacement);
                    assert_ne!(original_witness.0, replacement_witness.0);
                    assert_ne!(original_witness.1, replacement_witness.1);
                }
                let fresh = file::RetainedReview::read(replacement, input())
                    .unwrap()
                    .qualify(replacement);
                let fresh = serde_json::to_value(fresh).unwrap();
                assert_eq!(fresh["status"], "current");
                assert_eq!(fresh["canSave"], true);
                assert_eq!(fresh["file"]["contents"]["revision"], json!(revision));
                assert_eq!(store_bytes(replacement), copied);
                current_root = replacement;
            }
            "materials" | "documents" => {
                let leaf = root.join(if fault == "materials" {
                    FILE
                } else {
                    "career-documents.sqlite3"
                });
                fs::rename(&leaf, &held).unwrap();
                fs::copy(&held, &leaf).unwrap();
            }
            "head" => {
                saved(
                    save(
                        &root,
                        request(
                            anchor.clone(),
                            Some(revision.id),
                            wording("", "New head", ""),
                        ),
                    )
                    .unwrap(),
                );
            }
            "source" => fs::rename(root.join("goal-vacancies.sqlite3"), &held).unwrap(),
            _ => unreachable!(),
        }
        let before = store_bytes(current_root);
        let result = serde_json::to_value(prepared.qualify(current_root)).unwrap();
        assert_eq!(result["file"]["contents"]["revision"], json!(revision));
        match fault {
            "head" => assert_eq!(result["status"], "earlier"),
            "documents" => {
                assert_eq!(result["status"], "current");
                assert_eq!(result["canSave"], false);
            }
            _ => assert_eq!(result["status"], "held"),
        }
        assert!(
            before == store_bytes(current_root),
            "{fault} changed a store during review"
        );
    }
}

#[test]
fn passive_file_eligibility_distinguishes_an_absent_destination_from_sidecars_or_an_unrecognized_store()
 {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, true));
    let mut new_request = fixture.request.clone();
    new_request.operation_id = Some(Uuid::new_v4());
    new_request.narrative = None;
    let original = crate::campaign_materials::Reviews::default()
        .review(root, new_request)
        .unwrap()
        .operation;
    let anchor = anchor(&fixture, original);
    let revision = saved(
        save(
            root,
            request(
                anchor.clone(),
                None,
                wording("My independent wording", "", ""),
            ),
        )
        .unwrap(),
    );
    let observe = || {
        let input =
            serde_json::from_value(json!({ "anchor": anchor, "revisionId": revision.id })).unwrap();
        let before = store_bytes(root);
        let result = serde_json::to_value(
            file::RetainedReview::read(root, input)
                .unwrap()
                .qualify(root),
        )
        .unwrap();
        assert!(before == store_bytes(root));
        assert_eq!(result["status"], "current");
        result["canSave"].as_bool().unwrap()
    };
    fs::rename(
        root.join("career-documents.sqlite3"),
        root.join("held-documents.sqlite3"),
    )
    .unwrap();
    assert!(observe());
    for suffix in ["-wal", "-shm", "-journal"] {
        let sidecar = root.join(format!("career-documents.sqlite3{suffix}"));
        fs::write(&sidecar, "fixture only").unwrap();
        assert!(!observe());
        fs::remove_file(sidecar).unwrap();
    }
    fs::copy(
        root.join(crate::campaign_materials::FILE),
        root.join("career-documents.sqlite3"),
    )
    .unwrap();
    assert!(!observe());
}
