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
    // An edit of an ordinary letter is not a personal letter. Kareero still cannot send it:
    // packet preparation and the sending claim accept only a letter's reviewed original.
    assert_eq!(
        crate::campaign_materials::is_personal_letter_document(
            root,
            &member.member.file_version_id,
            &member.member.content_digest
        ),
        Ok(false)
    );
    assert!(crate::campaign_materials::packet_member_blocks_contact(root, &member).is_err());
    assert_eq!(
        crate::goal_agent::material_claim_refusal(root, std::slice::from_ref(&member))
            .map(|refusal| refusal.code),
        Some("stale_packet")
    );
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

fn packet_letter_reference(
    root: &Path,
    campaign: Uuid,
    assessment: Uuid,
    selection: &crate::vacancy_assessment::Selection,
    cv: &Operation,
    extra: Option<&crate::career_documents::StoredDocument>,
) -> serde_json::Value {
    let reviews = Reviews::default();
    reviews.present(root, cv).unwrap();
    let document = reviews.save(root, cv).unwrap();
    packet_letter_document_reference(root, campaign, assessment, selection, &document, extra)
}

fn packet_letter_document_reference(
    root: &Path,
    campaign: Uuid,
    assessment: Uuid,
    selection: &crate::vacancy_assessment::Selection,
    document: &crate::career_documents::StoredDocument,
    extra: Option<&crate::career_documents::StoredDocument>,
) -> serde_json::Value {
    use crate::campaign_document_packet as packet;

    let member = |document: &crate::career_documents::StoredDocument, role| packet::Member {
        role,
        file_version_id: document.file_version_id.clone(),
        filename: document.filename.clone(),
        content_digest: document.content_digest.clone(),
    };
    let mut members = vec![member(document, packet::Role::Cv)];
    if let Some(extra) = extra {
        members.push(member(extra, packet::Role::CoverLetter));
    }
    let packets = packet::Reviews::default();
    let reviewed = packets
        .review(root, campaign, assessment, selection, &members)
        .unwrap();
    let packet = packets.save(root, &reviewed.operation).unwrap();
    assert_eq!(packet.state, packet::State::Saved);
    json!({
        "packet": packet, "memberIndex": 0,
        "entry": {"goalId": selection.goal_id, "campaignId": campaign, "vacancyId": selection.vacancy_id}
    })
}

fn packet_letter_read(
    root: &Path,
    window: &str,
    envelope: &serde_json::Value,
) -> serde_json::Value {
    use crate::campaign_document_packet::saved_letters;

    serde_json::to_value(saved_letters::read(root, window, envelope)).unwrap()
}

fn claimed_letter_input(
    root: &Path,
    anchor: &ActiveAnchor,
    revision: &Revision,
) -> serde_json::Value {
    let review = json!({"anchor": anchor, "revisionId": revision.id});
    let displayed = serde_json::to_value(
        file::review(root, serde_json::from_value(review.clone()).unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(displayed["status"], "current");
    json!({
        "review": review, "requestId": Uuid::new_v4(),
        "reviewDigest": displayed["file"]["reviewDigest"]
    })
}

fn save_packet_separate_letter(
    root: &Path,
    anchor: &ActiveAnchor,
    opening: &str,
) -> (Revision, serde_json::Value, serde_json::Value) {
    let revision = saved(
        save(
            root,
            request(anchor.clone(), None, wording(opening, "", "")),
        )
        .unwrap(),
    );
    let input = claimed_letter_input(root, anchor, &revision);
    let result =
        serde_json::to_value(file::save(root, serde_json::from_value(input).unwrap()).unwrap())
            .unwrap();
    assert_eq!(result["status"], "saved");
    let pin = json!({
        "original": anchor.original, "revisionId": revision.id, "ordinal": revision.ordinal,
        "origin": result["origin"], "document": result["document"]
    });
    (revision, pin, result["file"].clone())
}

#[test]
fn saved_cv_packet_lists_and_opens_exact_separate_versions_after_cold_read_and_file_loss() {
    use crate::{campaign::draft_order_fixture, campaign_document_packet as packet};

    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let Scope::Campaign(campaign) = fixture.scope else {
        unreachable!()
    };
    let reference = packet_letter_reference(
        root,
        campaign,
        fixture.request.assessment_id,
        &fixture.request.selection,
        &fixture.cv,
        None,
    );
    let mixed = packet_letter_reference(
        root,
        campaign,
        fixture.request.assessment_id,
        &fixture.request.selection,
        &fixture.cv,
        Some(&fixture.originals[0].1),
    );
    let anchors = fixture
        .originals
        .each_ref()
        .map(|(original, _)| anchor(&fixture, original.clone()));
    let (first, first_pin, first_file) =
        save_packet_separate_letter(root, &anchors[0], "Exact older letter.");
    let (_, second_pin, second_file) = save_packet_separate_letter(
        root,
        &anchors[1],
        "Different original with the same filename.",
    );
    assert_eq!(
        first_pin["document"]["filename"],
        second_pin["document"]["filename"]
    );
    assert_ne!(
        first_pin["document"]["fileVersionId"],
        second_pin["document"]["fileVersionId"]
    );

    let latest = saved(
        save(
            root,
            request(
                anchors[0].clone(),
                Some(first.id),
                wording("A later draft without a file.", "", ""),
            ),
        )
        .unwrap(),
    );
    assert_ne!(latest.id, first.id);

    let goal = Uuid::parse_str(&fixture.request.selection.goal_id).unwrap();
    let other =
        tauri::async_runtime::block_on(draft_order_fixture::assessment_only(root, goal, "484802"));
    let Scope::Campaign(other_campaign) = other.scope else {
        unreachable!()
    };
    let mut other_request = fixture.request.clone();
    other_request.operation_id = Some(Uuid::new_v4());
    other_request.kind = Kind::Cv;
    other_request.campaign_id = Some(other_campaign);
    other_request.assessment_id = other.assessment;
    other_request.selection = other.selection.clone();
    let other_cv = Reviews::default()
        .review(root, other_request)
        .unwrap()
        .operation;
    let other_reference = packet_letter_reference(
        root,
        other_campaign,
        other.assessment,
        &other.selection,
        &other_cv,
        None,
    );

    // Genuinely advance the adopted vacancy while retaining the generated CV and its original receipt.
    advance_packet_adoption(root, campaign, &fixture.request.selection);
    let before = store_bytes(root);
    let list =
        |reference: &serde_json::Value| json!({"input": {"action":"list", "reference":reference}});
    let open = |pin: &serde_json::Value| json!({"input": {"action":"open", "reference":reference, "pin":pin}});
    let unavailable = json!({"state": "unavailable"});
    let listed = packet_letter_read(root, "main", &list(&reference));
    assert_eq!(listed["state"], "listed");
    assert_eq!(listed["reference"], reference);
    assert_eq!(listed["incomplete"], false);
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    for (pin, file) in [(&first_pin, &first_file), (&second_pin, &second_file)] {
        assert!(items.contains(&json!({"status":"saved", "pin":pin})));
        assert_eq!(
            packet_letter_read(root, "main", &open(pin)),
            json!({"state":"opened", "reference":reference, "pin":pin, "file":file})
        );
    }
    let mut crossed_pin = first_pin.clone();
    crossed_pin["original"] = second_pin["original"].clone();
    assert_eq!(
        packet_letter_read(root, "main", &open(&crossed_pin)),
        unavailable
    );
    crossed_pin = first_pin.clone();
    crossed_pin["revisionId"] = json!(latest.id);
    assert_eq!(
        packet_letter_read(root, "main", &open(&crossed_pin)),
        unavailable
    );
    assert_eq!(packet_letter_read(root, "main", &list(&mixed)), unavailable);
    assert_eq!(
        packet_letter_read(root, "main", &list(&other_reference)),
        json!({"state":"listed", "reference":other_reference, "items":[], "incomplete":false})
    );
    let mut wrong_packet = open(&first_pin);
    wrong_packet["input"]["reference"] = other_reference;
    assert_eq!(packet_letter_read(root, "main", &wrong_packet), unavailable);
    let mut wrong_entry = reference.clone();
    wrong_entry["entry"]["campaignId"] = json!(Uuid::new_v4());
    assert_eq!(
        packet_letter_read(root, "main", &list(&wrong_entry)),
        unavailable
    );
    wrong_entry = reference.clone();
    wrong_entry["memberIndex"] = json!(1);
    assert_eq!(
        packet_letter_read(root, "main", &list(&wrong_entry)),
        unavailable
    );
    assert_eq!(
        packet_letter_read(root, "other", &list(&reference)),
        unavailable
    );
    let mut extra = open(&first_pin);
    extra["input"]["path"] = json!("not a native input");
    assert_eq!(packet_letter_read(root, "main", &extra), unavailable);
    let operation: packet::Operation =
        serde_json::from_value(reference["packet"]["operation"].clone()).unwrap();
    assert_eq!(
        json!(packet::check(root, &operation).unwrap().unwrap()),
        reference["packet"]
    );
    assert_eq!(store_bytes(root), before);

    let db = Connection::open(root.join(crate::career_documents::FILE)).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE document_versions SET bytes=X'' WHERE version_id=?1",
            [first_pin["document"]["fileVersionId"].as_str().unwrap()],
        )
        .unwrap(),
        1
    );
    drop(db);
    let lost = store_bytes(root);
    let listed = packet_letter_read(root, "main", &list(&reference));
    assert_eq!(listed["reference"], reference);
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.contains(&json!({"status":"unavailable", "pin":first_pin})));
    assert!(items.contains(&json!({"status":"saved", "pin":second_pin})));
    assert_eq!(
        packet_letter_read(root, "main", &open(&first_pin)),
        unavailable
    );
    assert_eq!(
        packet_letter_read(root, "main", &open(&second_pin))["file"],
        second_file
    );
    assert_eq!(store_bytes(root), lost);
}

#[test]
fn packet_letter_discovery_distinguishes_empty_pending_and_unrecorded_file_custody() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let Scope::Campaign(campaign) = fixture.scope else {
        unreachable!()
    };
    let reference = packet_letter_reference(
        root,
        campaign,
        fixture.request.assessment_id,
        &fixture.request.selection,
        &fixture.cv,
        None,
    );
    let list = json!({"input":{"action":"list", "reference":reference}});
    let expected = |incomplete| {
        json!({
            "state":"listed", "reference":reference, "items":[], "incomplete":incomplete
        })
    };
    let pending = anchor(&fixture, fixture.originals[0].0.clone());
    let revision = saved(
        save(
            root,
            request(
                pending.clone(),
                None,
                wording("Authored and still separate.", "", ""),
            ),
        )
        .unwrap(),
    );
    let intent = claimed_letter_input(root, &pending, &revision);
    let unclaimed = store_bytes(root);
    assert_eq!(packet_letter_read(root, "main", &list), expected(false));
    assert_eq!(store_bytes(root), unclaimed);

    let interrupted = std::panic::catch_unwind(|| {
        file::save_with_hooks(
            root,
            serde_json::from_value(intent.clone()).unwrap(),
            || {},
            || panic!("synthetic interruption after claim commit"),
        )
    });
    assert!(interrupted.is_err());
    let check = || {
        serde_json::to_value(
            file::check(root, serde_json::from_value(intent.clone()).unwrap()).unwrap(),
        )
        .unwrap()
    };
    assert_eq!(check()["status"], "pending");
    let pending_bytes = store_bytes(root);
    assert_eq!(packet_letter_read(root, "main", &list), expected(true));
    assert_eq!(store_bytes(root), pending_bytes);

    let complete = serde_json::to_value(
        file::finish(root, serde_json::from_value(intent.clone()).unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(complete["status"], "saved");
    let pin = json!({
        "original":pending.original, "revisionId":revision.id, "ordinal":revision.ordinal,
        "origin":complete["origin"], "document":complete["document"]
    });
    let db = Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE letter_file_claims SET receipt=NULL WHERE request=?1",
            [intent["requestId"].as_str().unwrap()],
        )
        .unwrap(),
        1
    );
    drop(db);
    // Verified physical bytes alone still satisfy the existing file Check.
    assert_eq!(check()["status"], "saved");
    let unrecorded = store_bytes(root);
    assert_eq!(packet_letter_read(root, "main", &list), expected(true));
    assert_eq!(
        packet_letter_read(
            root,
            "main",
            &json!({"input":{"action":"open", "reference":reference, "pin":pin}})
        ),
        json!({"state":"unavailable"})
    );
    assert_eq!(store_bytes(root), unrecorded);
}

#[test]
fn a_damaged_original_record_leaves_the_other_saved_letters_of_a_packet_listed() {
    one_unverified_original_leaves_the_other_saved_letters_listed(|db, operation| {
        assert_eq!(
            db.execute(
                "UPDATE material_reviews SET record='damaged' WHERE operation=?1",
                [operation],
            )
            .unwrap(),
            1
        );
    });
}

#[test]
fn a_reused_original_operation_leaves_the_other_saved_letters_of_a_packet_listed() {
    one_unverified_original_leaves_the_other_saved_letters_listed(|db, operation| {
        let tx = db.unchecked_transaction().unwrap();
        crate::campaign_materials::storage_schema::enable_graphical_cvs(&tx).unwrap();
        tx.execute(
            "INSERT INTO graphical_cv_reviews VALUES (?1,?2,?3,'{}',X'',NULL,NULL)",
            [
                operation,
                &uuid::Uuid::new_v4().to_string(),
                &"a".repeat(64),
            ],
        )
        .unwrap();
        tx.commit().unwrap();
    });
}

fn one_unverified_original_leaves_the_other_saved_letters_listed(spoil: fn(&Connection, &str)) {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let reference = provided_packet(root, &fixture);
    let anchors = fixture
        .originals
        .each_ref()
        .map(|(original, _)| anchor(&fixture, original.clone()));
    let (_, damaged_pin, _) =
        save_packet_separate_letter(root, &anchors[0], "Its original record gets spoiled.");
    let (_, kept_pin, kept_file) =
        save_packet_separate_letter(root, &anchors[1], "Still listed and openable.");
    let db = Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
    spoil(&db, &anchors[0].original.operation_id.to_string());
    drop(db);
    let before = store_bytes(root);
    assert_eq!(
        packet_letter_read(
            root,
            "main",
            &json!({"input":{"action":"list", "reference":reference}})
        ),
        json!({
            "state":"listed", "reference":reference,
            "items":[{"status":"saved", "pin":kept_pin}], "incomplete":true
        })
    );
    let open = |pin: &serde_json::Value| {
        packet_letter_read(
            root,
            "main",
            &json!({"input":{"action":"open", "reference":reference, "pin":pin}}),
        )
    };
    assert_eq!(open(&damaged_pin), json!({"state":"unavailable"}));
    assert_eq!(
        open(&kept_pin),
        json!({"state":"opened", "reference":reference, "pin":kept_pin, "file":kept_file})
    );
    assert_eq!(store_bytes(root), before);
}

pub(super) fn provided_packet(
    root: &Path,
    fixture: &standalone_letter::tests::LetterFixture,
) -> serde_json::Value {
    use crate::{
        application_packet::{Paragraph, ParagraphStyle},
        career_documents::{DocumentOrigin, DocumentStore, inspect},
        packet_export::doc_bytes,
    };

    let Scope::Campaign(campaign) = fixture.scope else {
        unreachable!()
    };
    let cv = inspect(
        "Provided warehouse CV.docx",
        doc_bytes(&[
            Paragraph {
                style: ParagraphStyle::Title,
                text: "Synthetic warehouse CV".into(),
            },
            Paragraph {
                style: ParagraphStyle::Body,
                text: "Inspected incoming goods.".into(),
            },
        ])
        .unwrap(),
    )
    .unwrap();
    let store = DocumentStore::new(root);
    let imported = store
        .import(
            &cv,
            &cv.metadata().token,
            &cv.metadata().content_digest,
            "document",
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap();
    assert_eq!(
        store
            .document_operation(&imported.file_version_id, &imported.content_digest)
            .unwrap()
            .1,
        DocumentOrigin::Provided
    );
    packet_letter_document_reference(
        root,
        campaign,
        fixture.request.assessment_id,
        &fixture.request.selection,
        &imported,
        None,
    )
}

#[test]
fn provided_cv_packet_distinguishes_the_prior_letter_schema_from_a_lost_materials_store() {
    use crate::campaign_materials::FILE;

    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let reference = provided_packet(root, &fixture);
    let list = json!({"input": {"action":"list", "reference":reference}});
    let anchor = anchor(&fixture, fixture.originals[0].0.clone());
    let revision = saved(
        save(
            root,
            request(
                anchor.clone(),
                None,
                wording("My separately authored letter.", "", ""),
            ),
        )
        .unwrap(),
    );
    {
        let materials = Connection::open_with_flags(
            root.join(FILE),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        assert_eq!(
            storage_schema::recognize(&materials).unwrap(),
            storage_schema::Catalogue::Authored
        );
    }
    let prior = store_bytes(root);
    assert_eq!(
        packet_letter_read(root, "main", &list),
        json!({
            "state":"listed", "reference":reference, "items":[], "incomplete":false
        })
    );
    assert_eq!(store_bytes(root), prior);

    let input = claimed_letter_input(root, &anchor, &revision);
    let result = json!(file::save(root, serde_json::from_value(input).unwrap()).unwrap());
    assert_eq!(result["status"], "saved");
    let pin = json!({
        "original": anchor.original, "revisionId": revision.id, "ordinal": revision.ordinal,
        "origin": result["origin"], "document": result["document"],
    });
    let open = json!({"input":{"action":"open", "reference":reference, "pin":pin}});
    let saved = store_bytes(root);
    assert_eq!(
        packet_letter_read(root, "main", &list),
        json!({
            "state":"listed", "reference":reference, "items":[{"status":"saved", "pin":pin}],
            "incomplete":false
        })
    );
    assert_eq!(
        packet_letter_read(root, "main", &open),
        json!({
            "state":"opened", "reference":reference, "pin":pin, "file":result["file"]
        })
    );
    assert_eq!(store_bytes(root), saved);

    let retired = tempfile::tempdir().unwrap();
    fs::rename(root.join(FILE), retired.path().join(FILE)).unwrap();
    let surviving = store_bytes(root);
    let listed = packet_letter_read(root, "main", &list);
    assert!(
        listed == json!({"state":"unavailable"})
            || listed
                == json!({
                    "state":"listed", "reference":reference, "items":[], "incomplete":true
                }),
        "lost Materials cannot prove an empty saved-letter history"
    );
    assert_eq!(
        packet_letter_read(root, "main", &open),
        json!({"state":"unavailable"})
    );
    assert_eq!(store_bytes(root), surviving);
    assert_eq!(fs::read(retired.path().join(FILE)).unwrap(), saved[FILE]);
}

fn advance_packet_adoption(
    root: &Path,
    campaign: Uuid,
    selection: &crate::vacancy_assessment::Selection,
) -> crate::vacancy_assessment::official_observation::OfficialObservation {
    use crate::{campaign::draft_order_fixture, vacancy_store::VacancyStore};

    let vacancies = VacancyStore::new(root);
    let original = vacancies
        .get(&selection.goal_id, &selection.vacancy_id)
        .unwrap()
        .unwrap();
    draft_order_fixture::retain_newer_observation(root, campaign, false);
    let campaigns = Connection::open_with_flags(
        root.join("campaigns.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let evidence: String = campaigns
        .query_row(
            "SELECT evidence FROM attempts WHERE campaign=?1 ORDER BY due DESC LIMIT 1",
            [campaign.to_string()],
            |row| row.get(0),
        )
        .unwrap();
    let observation = serde_json::from_value(
        serde_json::from_str::<serde_json::Value>(&evidence).unwrap()["postings"][0]["observation"]
            .clone(),
    )
    .unwrap();
    let updated = vacancies
        .adopt_official(&selection.goal_id, &observation)
        .unwrap();
    assert_eq!(updated.vacancy_id, original.vacancy_id);
    assert_ne!(updated.official_source, original.official_source);
    observation
}

#[test]
fn packet_letter_keeps_the_archived_publication_after_the_same_vacancy_is_adopted_again() {
    use crate::vacancy_store::VacancyStore;

    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let Scope::Campaign(campaign) = fixture.scope else {
        unreachable!()
    };
    let reference = provided_packet(root, &fixture);
    let anchor = anchor(&fixture, fixture.originals[0].0.clone());
    let (_, pin, _) = save_packet_separate_letter(
        root,
        &anchor,
        "Keep the original publication with my letter.",
    );
    let input = [
        json!({"input":{"action":"list", "reference":reference}}),
        json!({"input":{"action":"open", "reference":reference, "pin":pin}}),
    ];
    let [listed, opened] = input
        .each_ref()
        .map(|request| packet_letter_read(root, "main", request));
    assert_eq!(listed["state"], "listed");
    assert_eq!(opened["state"], "opened");
    let selection = &fixture.request.selection;
    let vacancies = VacancyStore::new(root);
    let observation = advance_packet_adoption(root, campaign, selection);
    let later = store_bytes(root);
    assert_eq!(packet_letter_read(root, "main", &input[0]), listed);
    assert_eq!(packet_letter_read(root, "main", &input[1]), opened);
    assert_eq!(store_bytes(root), later);

    let goals = crate::goal_store::GoalStore::new(root)
        .list_saved_goals(None)
        .unwrap();
    let other = goals
        .goals
        .iter()
        .find(|goal| goal.id != selection.goal_id)
        .unwrap();
    let crossed = vacancies.adopt_official(&other.id, &observation).unwrap();
    assert_ne!(crossed.vacancy_id, selection.vacancy_id);
    let db = Connection::open(root.join("goal-vacancies.sqlite3")).unwrap();
    assert_eq!(
        db.execute(
            "DELETE FROM vacancies WHERE goal_id=?1 AND vacancy_id=?2",
            rusqlite::params![selection.goal_id, selection.vacancy_id]
        )
        .unwrap(),
        1
    );
    drop(db);
    let before_refusal = store_bytes(root);
    for request in &input {
        assert_eq!(
            packet_letter_read(root, "main", request),
            json!({"state":"unavailable"})
        );
    }
    assert_eq!(store_bytes(root), before_refusal);
}

#[test]
fn packet_letter_refuses_a_crossed_source_without_losing_the_original_adoption() {
    use crate::{
        assessment_store,
        campaign::{draft_order_fixture, matching::historical_file::with_packet_publication},
        vacancy_assessment::{EvidenceSource, matching::ObservationVersion},
        vacancy_store::VacancyStore,
    };
    use std::cell::Cell;

    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let Scope::Campaign(campaign) = fixture.scope else {
        unreachable!()
    };
    let reference = provided_packet(root, &fixture);
    let binding = &reference["packet"]["binding"];
    let selection = &fixture.request.selection;
    let source: EvidenceSource = serde_json::from_value(binding["source"].clone()).unwrap();
    let publication: ObservationVersion =
        serde_json::from_value(binding["eligibility"]["observationRevision"].clone()).unwrap();
    let goal = Uuid::parse_str(&selection.goal_id).unwrap();
    let different =
        tauri::async_runtime::block_on(draft_order_fixture::assessment_only(root, goal, "484802"));
    let vacancies = VacancyStore::new(root);
    let foreign = vacancies
        .get(&selection.goal_id, &different.selection.vacancy_id)
        .unwrap()
        .unwrap();
    let foreign =
        assessment_store::choice(&source.goal_title, &foreign, selection.posting_index).unwrap();
    assert_ne!(foreign.source.official_source, source.official_source);
    let original = vacancies
        .get(&selection.goal_id, &selection.vacancy_id)
        .unwrap()
        .unwrap();
    assert_eq!(original.official_source, source.official_source);

    let crossed = EvidenceSource {
        official_source: foreign.source.official_source,
        source: foreign.source.source,
        ..source.clone()
    };
    let mut crossed_selection = selection.clone();
    crossed_selection.revision = assessment_store::evidence_revision(&crossed).unwrap();
    let before = store_bytes(root);
    let entered = Cell::new(false);
    assert!(
        with_packet_publication(
            root,
            campaign,
            fixture.request.assessment_id,
            &crossed_selection,
            &publication,
            &crossed,
            || {
                entered.set(true);
                Ok(())
            },
        )
        .is_err()
    );
    assert!(
        !entered.get(),
        "crossed source cannot reach letter contents despite intact adoption"
    );
    assert_eq!(store_bytes(root), before);
    // A saved row which is not JSON does not hide the authorization of this selection.
    let db = rusqlite::Connection::open(root.join("campaigns.sqlite3")).unwrap();
    db.execute(
        "INSERT INTO requests VALUES('unread','unread','not a record')",
        [],
    )
    .unwrap();
    drop(db);
    let before = store_bytes(root);
    with_packet_publication(
        root,
        campaign,
        fixture.request.assessment_id,
        selection,
        &publication,
        &source,
        || {
            entered.set(true);
            Ok(())
        },
    )
    .unwrap();
    assert!(entered.get());
    assert_eq!(
        vacancies
            .get(&selection.goal_id, &selection.vacancy_id)
            .unwrap(),
        Some(original)
    );
    assert_eq!(store_bytes(root), before);
}

#[cfg(target_os = "linux")]
#[test]
fn packet_letter_refuses_a_committed_change_on_the_same_inode_at_final_custody() {
    use crate::campaign_document_packet::saved_letters;
    use std::{cell::Cell, os::unix::fs::MetadataExt};

    for (open, materials) in [(false, true), (true, true), (false, false), (true, false)] {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
        let reference = provided_packet(root, &fixture);
        let anchor = anchor(&fixture, fixture.originals[0].0.clone());
        let (_, pin, _) = save_packet_separate_letter(
            root,
            &anchor,
            "Read this only under the exact final custody.",
        );
        let request = if open {
            json!({"input":{"action":"open", "reference":reference, "pin":pin}})
        } else {
            json!({"input":{"action":"list", "reference":reference}})
        };
        assert_eq!(
            packet_letter_read(root, "main", &request)["state"],
            if open { "opened" } else { "listed" }
        );
        let (leaf, sql, id) = if materials {
            (
                crate::campaign_materials::FILE,
                "UPDATE letter_file_claims SET receipt=NULL WHERE request=?1",
                pin["origin"]["operationId"].as_str().unwrap(),
            )
        } else {
            (
                crate::career_documents::FILE,
                "UPDATE document_versions SET bytes=X'' WHERE version_id=?1",
                pin["document"]["fileVersionId"].as_str().unwrap(),
            )
        };
        let path = root.join(leaf);
        let original = fs::metadata(&path).unwrap().ino();
        let before = store_bytes(root);
        let committed = Cell::new(false);
        let result = saved_letters::read_with_final_custody_hook(root, "main", &request, || {
            let db = Connection::open(&path).unwrap();
            assert_eq!(
                db.execute(sql, [id])
                    .expect("the changed row must commit at this cut"),
                1
            );
            drop(db);
            assert_eq!(fs::metadata(&path).unwrap().ino(), original);
            assert_ne!(fs::read(&path).unwrap(), before[leaf]);
            committed.set(true);
        });
        assert!(
            committed.get(),
            "a blocked or skipped write does not prove refusal after commit"
        );
        assert_eq!(json!(result), json!({"state":"unavailable"}));
        let after = store_bytes(root);
        assert!(
            before
                .iter()
                .all(|(name, bytes)| name == leaf || after.get(name) == Some(bytes))
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn packet_letter_refuses_byte_equal_source_replacement_at_the_final_custody_boundary() {
    use crate::campaign_document_packet::saved_letters;
    use std::{cell::Cell, os::unix::fs::MetadataExt};

    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let reference = provided_packet(root, &fixture);
    let anchor = anchor(&fixture, fixture.originals[0].0.clone());
    let (_, pin, _) = save_packet_separate_letter(
        root,
        &anchor,
        "Retained text must be withheld after replacement.",
    );
    let retired = tempfile::tempdir().unwrap();
    let before = store_bytes(root);
    for input in [
        json!({"input":{"action":"list", "reference":reference}}),
        json!({"input":{"action":"open", "reference":reference, "pin":pin}}),
    ] {
        assert_ne!(
            packet_letter_read(root, "main", &input),
            json!({"state":"unavailable"})
        );
        for leaf in [
            "campaign-document-packets.sqlite3",
            crate::campaign_materials::FILE,
            crate::career_documents::FILE,
        ] {
            let path = root.join(leaf);
            let held = retired.path().join(leaf);
            let original = fs::metadata(&path).unwrap().ino();
            let called = Cell::new(false);
            let result = saved_letters::read_with_final_custody_hook(root, "main", &input, || {
                assert!(!called.replace(true));
                fs::rename(&path, &held).unwrap();
                fs::copy(&held, &path).unwrap();
                assert_ne!(fs::metadata(&path).unwrap().ino(), original);
                assert_eq!(fs::read(&path).unwrap(), before[leaf]);
            });
            assert!(
                called.get(),
                "the original read did not reach final custody for {leaf}"
            );
            assert_eq!(json!(result), json!({"state":"unavailable"}));
            assert_eq!(store_bytes(root), before);
            assert_eq!(fs::read(&held).unwrap(), before[leaf]);
            fs::remove_file(&path).unwrap();
            fs::rename(&held, &path).unwrap();
            assert_eq!(fs::metadata(&path).unwrap().ino(), original);
        }
    }
}

#[test]
fn genuine_locally_prepared_cv_packet_keeps_the_separate_saved_letter_read_only() {
    use crate::{
        campaign_document_packet as packet, campaign_materials::draft_order::wording as cv_words,
        career_documents::StoredDocument,
    };

    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let Scope::Campaign(campaign) = fixture.scope else {
        unreachable!()
    };
    let reviews = Reviews::default();
    let context = json!({
        "campaignId":campaign, "assessmentId":fixture.request.assessment_id, "selection":fixture.request.selection,
    });
    let cv = json!(
        draft_order::take_over(
            root,
            serde_json::from_value(json!({"context":context, "review":fixture.cv})).unwrap(),
        )
        .unwrap()
    );
    let fact = &fixture.request.facts[0];
    let edit = cv_words::review(
        root,
        serde_json::from_value(json!({
            "binding":cv["binding"], "requestId":Uuid::new_v4(), "parent":cv["head"]["operation"],
            "target":{"factId":fact.id,"factRevision":fact.revision,"emittedOrdinal":1},
            "proposed":"Inspected incoming goods before confirming delivery.",
        }))
        .unwrap(),
    )
    .unwrap();
    cv_words::stage(
        root,
        cv_words::StageInput {
            request: edit.wording.request.clone(),
            review_digest: edit.review_digest.clone(),
            accuracy_confirmed: true,
        },
    )
    .unwrap();
    cv_words::commit(
        root,
        cv_words::ReceiptInput {
            binding: edit.wording.request.binding.clone(),
            request_id: edit.wording.request.request_id,
            review_digest: edit.review_digest,
        },
    )
    .unwrap();
    let export: draft_order::ExportInput = serde_json::from_value(json!({
        "scope":cv["binding"]["scope"], "draftId":cv["binding"]["draftId"], "revision":edit.wording.candidate,
    })).unwrap();
    draft_order::present_file(&reviews, root, export.clone()).unwrap();
    let exported = json!(draft_order::save_file(&reviews, root, export).unwrap());
    let document: StoredDocument = serde_json::from_value(exported["document"].clone()).unwrap();
    let reference = packet_letter_document_reference(
        root,
        campaign,
        fixture.request.assessment_id,
        &fixture.request.selection,
        &document,
        None,
    );
    assert_eq!(
        reference["packet"]["binding"]["localPreparation"],
        "edited_cv"
    );
    let receipt: packet::Receipt = serde_json::from_value(reference["packet"].clone()).unwrap();
    assert!(!receipt.allows_channel_context(root).unwrap());

    let anchor = anchor(&fixture, fixture.originals[0].0.clone());
    let (_, pin, file) =
        save_packet_separate_letter(root, &anchor, "Exact separate wording beside my edited CV.");
    advance_packet_adoption(root, campaign, &fixture.request.selection);
    let before = store_bytes(root);
    assert_eq!(
        packet_letter_read(
            root,
            "main",
            &json!({"input":{"action":"list", "reference":reference}})
        ),
        json!({"state":"listed", "reference":reference, "items":[{"status":"saved", "pin":pin}], "incomplete":false})
    );
    assert_eq!(
        packet_letter_read(
            root,
            "main",
            &json!({"input":{"action":"open", "reference":reference, "pin":pin}})
        ),
        json!({"state":"opened", "reference":reference, "pin":pin, "file":file})
    );
    assert!(!receipt.allows_channel_context(root).unwrap());
    assert_eq!(
        packet::check(root, &receipt.operation).unwrap(),
        Some(receipt)
    );
    assert_eq!(store_bytes(root), before);
}

#[test]
fn saved_packet_letter_lists_and_opens_after_a_restart_gives_the_disk_another_number() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
    let reference = provided_packet(root, &fixture);
    let anchor = anchor(&fixture, fixture.originals[0].0.clone());
    let (revision, pin, file) =
        save_packet_separate_letter(root, &anchor, "Wording saved before the restart.");
    let request: super::super::file_claims::FileRequest = serde_json::from_value(json!({
        "anchor": anchor, "revisionId": revision.id,
        "requestId": pin["origin"]["operationId"], "reviewDigest": pin["origin"]["reviewDigest"],
    }))
    .unwrap();
    // Change only the recorded device numbers, as a restart can on btrfs.
    let renumber = |recorded: &mut crate::store_file::Witness| {
        recorded.0.0 += 1;
        recorded.1.0 += 1;
    };
    super::super::file_claims::rewrite_recorded_numbers(root, &request, renumber, renumber);
    let before = store_bytes(root);
    assert_eq!(
        packet_letter_read(
            root,
            "main",
            &json!({"input":{"action":"list", "reference":reference}})
        ),
        json!({
            "state":"listed", "reference":reference,
            "items":[{"status":"saved", "pin":pin}], "incomplete":false
        })
    );
    assert_eq!(
        packet_letter_read(
            root,
            "main",
            &json!({"input":{"action":"open", "reference":reference, "pin":pin}})
        ),
        json!({"state":"opened", "reference":reference, "pin":pin, "file":file})
    );
    assert_eq!(store_bytes(root), before);
}

#[test]
fn saved_packet_letter_lists_and_opens_after_a_later_materials_layout() {
    for enable in [
        storage_schema::enable_graphical_cvs,
        storage_schema::enable_photo_choices,
    ] {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = tauri::async_runtime::block_on(letter_fixture(root, false));
        let reference = provided_packet(root, &fixture);
        let anchor = anchor(&fixture, fixture.originals[0].0.clone());
        let (_, pin, file) =
            save_packet_separate_letter(root, &anchor, "Wording saved before the CV change.");
        {
            let mut db = Connection::open(root.join(crate::campaign_materials::FILE)).unwrap();
            let tx = db.transaction().unwrap();
            enable(&tx).unwrap();
            tx.commit().unwrap();
        }
        let before = store_bytes(root);
        assert_eq!(
            packet_letter_read(
                root,
                "main",
                &json!({"input":{"action":"list", "reference":reference}})
            ),
            json!({
                "state":"listed", "reference":reference,
                "items":[{"status":"saved", "pin":pin}], "incomplete":false
            })
        );
        assert_eq!(
            packet_letter_read(
                root,
                "main",
                &json!({"input":{"action":"open", "reference":reference, "pin":pin}})
            ),
            json!({"state":"opened", "reference":reference, "pin":pin, "file":file})
        );
        assert_eq!(store_bytes(root), before);
    }
}

/// Invented contact details, as a document holds them.
pub(in crate::campaign_materials) fn details() -> crate::contact_details::DocumentDetails {
    crate::contact_details::DocumentDetails::of(&crate::contact_details::Details {
        name: Some("Zoë Placeholder-Åkesson".into()),
        email: Some("zoe@example.invalid".into()),
        phone: Some("+00 000 000 000".into()),
        place: Some("دبي".into()),
        lines: vec!["example.invalid/zoe".into()],
    })
    .unwrap()
}

/// What a letter with [`details`] ends with.
pub(in crate::campaign_materials) const DETAIL_LINES: [&str; 5] = [
    "Zoë Placeholder-Åkesson",
    "zoe@example.invalid",
    "+00 000 000 000",
    "دبي",
    "example.invalid/zoe",
];

/// The paragraphs of a saved Word file, which holds the name and the details
/// once each and at its end.
pub(in crate::campaign_materials) fn signed_lines(
    root: &Path,
    document: &serde_json::Value,
) -> Vec<String> {
    use std::io::Read;

    let member = crate::career_documents::DocumentStore::new(root)
        .read_verified_members(&[crate::career_documents::DocumentMember {
            file_version_id: document["fileVersionId"].as_str().unwrap().into(),
            filename: document["filename"].as_str().unwrap().into(),
            content_digest: document["contentDigest"].as_str().unwrap().into(),
        }])
        .unwrap()
        .pop()
        .unwrap();
    let mut xml = String::new();
    zip::ZipArchive::new(std::io::Cursor::new(member.bytes))
        .unwrap()
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let lines: Vec<String> = xml
        .split("<w:t xml:space=\"preserve\">")
        .skip(1)
        .map(|part| part.split_once("</w:t>").unwrap().0.to_owned())
        .collect();
    assert_eq!(lines[lines.len() - DETAIL_LINES.len()..], DETAIL_LINES);
    for detail in DETAIL_LINES {
        assert_eq!(lines.iter().filter(|line| *line == detail).count(), 1);
    }
    lines
}

#[test]
fn an_edited_letter_keeps_the_details_of_its_original_through_save_check_finish_and_reopening() {
    for panta in [false, true] {
        let data = tempfile::tempdir().unwrap();
        let root = data.path();
        let fixture = tauri::async_runtime::block_on(letter_fixture(root, panta));
        let mut application = fixture.request.clone();
        application.operation_id = Some(Uuid::new_v4());
        let reviews = Reviews::default();
        let original = reviews
            .review_at_commit(root, application, Some(&details()), crate::campaign::now)
            .unwrap()
            .operation;
        reviews.present(root, &original).unwrap();
        let first_file = json!(reviews.save(root, &original).unwrap());
        let generated = signed_lines(root, &first_file);

        let anchor = anchor(&fixture, original);
        let revision = saved(
            save(
                root,
                request(
                    anchor.clone(),
                    None,
                    wording("My own opening", "", "Yours,"),
                ),
            )
            .unwrap(),
        );
        let selected = json!({"anchor": anchor, "revisionId": revision.id});
        let present = || {
            serde_json::to_value(
                file::review(root, serde_json::from_value(selected.clone()).unwrap()).unwrap(),
            )
            .unwrap()
        };
        let ready = present();
        assert_eq!(ready["status"], "current");
        assert_eq!(
            ready["file"]["contents"]["contactDetails"],
            json!(details())
        );
        let request_id = Uuid::new_v4();
        let input = || -> file::FileSaveInput {
            serde_json::from_value(json!({
                "review": selected, "requestId": request_id,
                "reviewDigest": ready["file"]["reviewDigest"],
            }))
            .unwrap()
        };
        let finished = std::cell::Cell::new(false);
        let result = file::save_with_hooks(
            root,
            input(),
            || {},
            || {
                let pending = json!(file::check(root, input()).unwrap());
                assert_eq!(pending["status"], "pending");
                assert_eq!(pending["canFinish"], true);
                let done = json!(file::finish(root, input()).unwrap());
                assert_eq!(done["status"], "saved");
                finished.set(true);
            },
        )
        .unwrap();
        assert!(finished.get());
        let result = json!(result);
        assert_eq!(result["status"], "saved");
        assert_eq!(result["file"], ready["file"]);

        let lines = signed_lines(root, &result["document"]);
        // The person's own closing still stands before the name.
        assert_eq!(lines[lines.len() - DETAIL_LINES.len() - 1], "Yours,");
        assert_eq!(lines[1], "My own opening");
        assert_ne!(lines, generated);

        let kept = store_bytes(root);
        assert_eq!(json!(file::check(root, input()).unwrap()), result);
        assert_eq!(json!(file::save(root, input()).unwrap()), result);
        assert_eq!(present()["file"], ready["file"]);
        assert_eq!(store_bytes(root), kept);

        if let Scope::Campaign(campaign) = fixture.scope {
            let reference = packet_letter_reference(
                root,
                campaign,
                fixture.request.assessment_id,
                &fixture.request.selection,
                &fixture.cv,
                None,
            );
            let pin = json!({
                "original": anchor.original, "revisionId": revision.id,
                "ordinal": revision.ordinal, "origin": result["origin"],
                "document": result["document"]
            });
            let opened = packet_letter_read(
                root,
                "main",
                &json!({"input":{"action":"open", "reference":reference, "pin":pin}}),
            );
            assert_eq!(opened["file"], ready["file"]);
        }
    }
}
