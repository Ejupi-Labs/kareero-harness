use super::*;

#[test]
fn a_later_restore_cannot_redirect_a_concurrent_omitted_file_claim() {
    tauri::async_runtime::block_on(async {
        for file_wins in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let original = section_revisions::reviewed_sections(root, true).await;
            let target = &original.head.order[1];
            let hidden = membership_save(root, &original, omit(&original, target));
            let file = export(&hidden);
            let reviews = Reviews::default();
            present_file(&reviews, root, file.clone()).unwrap();
            save_fixture(root, "file-input.json", &file);
            let writer = if file_wins {
                PausedChild::start(root, "save-draft-file", "after-draft-file-marker")
            } else {
                PausedChild::start(root, "outdated-draft-file", "before-draft-file-marker")
            };
            let returned = membership_save(
                root,
                &hidden,
                restore(&hidden, target, original.head.order.clone()),
            );
            assert_ne!(returned.head.operation, file.revision);
            let counts = material_counts(root);
            assert_eq!(counts.2, i64::from(file_wins));
            assert!(check_file(root, file.clone()).unwrap().document.is_none());
            assert!(
                check_file(root, export(&returned))
                    .unwrap()
                    .document
                    .is_none()
            );
            let retry = save_file(&reviews, root, file.clone());
            if file_wins {
                assert!(matches!(retry, Err(Error::WriteOutcomeUnknown)));
                let history = recorded_review(
                    root,
                    Uuid::parse_str(&file.scope.context.selection.goal_id).unwrap(),
                    file.revision.operation_id,
                )
                .unwrap()
                .unwrap();
                assert!(matches!(history.state, State::SavePending));
                assert!(history.document.is_none());
            } else {
                assert!(matches!(retry, Err(Error::StaleParent)));
            }
            assert!(!root.join("career-documents.sqlite3").exists());
            writer.release();
            let check = check_file(root, file.clone()).unwrap();
            if file_wins {
                let recovered = save_file(&Reviews::default(), root, file).unwrap();
                assert_eq!(check.document, Some(recovered.document.clone()));
                assert_eq!(recovered.revision, hidden.head.operation);
                let body = authored_docx_body(&read_saved_bytes(root, &recovered));
                assert!(!body.contains(PROJECT_WORDS));
                assert!(body.contains(REPEATED));
            } else {
                assert!(check.document.is_none() && check.origin.is_none());
                assert!(!root.join("career-documents.sqlite3").exists());
            }
            assert_eq!(material_counts(root), counts);
            assert_eq!(reopen(root, &original).head, returned.head);
        }
    });
}

#[test]
fn a_changed_hidden_fact_blocks_a_new_file_but_keeps_claimed_words_exact() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let original = section_revisions::reviewed_sections(root, panta).await;
            let target = &original.head.order[1];
            let hidden = membership_save(root, &original, omit(&original, target));
            let reviews = Reviews::default();
            let file = export(&hidden);
            present_file(&reviews, root, file.clone()).unwrap();
            let claimed = save_file(&reviews, root, file.clone()).unwrap();
            let words = read_saved_bytes(root, &claimed);
            let moved = membership_save(
                root,
                &hidden,
                request(&hidden, hidden.head.order.iter().rev().cloned().collect()),
            );
            present_file(&reviews, root, export(&moved)).unwrap();
            let paths = [
                root.join(crate::campaign_materials::FILE),
                root.join("career-documents.sqlite3"),
            ];
            let unchanged = paths.each_ref().map(|p| fs::read(p).unwrap());
            reconfirm_same_words(root, &original, target);
            assert!(matches!(
                present_file(&reviews, root, export(&moved)),
                Err(Error::StaleEvidence)
            ));
            assert!(matches!(
                save_file(&reviews, root, export(&moved)),
                Err(Error::StaleEvidence)
            ));
            assert!(check_file(root, export(&moved)).unwrap().document.is_none());
            assert_eq!(
                save_file(&Reviews::default(), root, file).unwrap().document,
                claimed.document
            );
            assert_eq!(read_saved_bytes(root, &claimed), words);
            assert_eq!(paths.each_ref().map(|p| fs::read(p).unwrap()), unchanged);
        }
    });
}

#[test]
fn incomplete_claims_or_altered_membership_bytes_cannot_supply_an_inspection() {
    tauri::async_runtime::block_on(async {
        for damage in [
            "marker", "claim", "draft", "digest", "root", "review", "document", "bytes",
        ] {
            let directory = tempfile::tempdir().unwrap();
            let profile =
                InspectionProfile::provision_new(&directory.path().join("synthetic")).unwrap();
            let root = profile.root();
            let original = section_revisions::reviewed_sections(root, true).await;
            let hidden = membership_save(root, &original, omit(&original, &original.head.order[1]));
            let reviews = Reviews::default();
            let file = export(&hidden);
            present_file(&reviews, root, file.clone()).unwrap();
            let receipt = save_file(&reviews, root, file.clone()).unwrap();
            let entry = SavedCvEntry::Receipt(&receipt);
            assert!(profile.prepare_saved_draft(entry).is_ok());
            let mut anchor = HistoryAnchor {
                goal_id: Uuid::new_v4(),
                review: hidden.head.operation.clone(),
            };
            assert!(
                profile
                    .prepare_saved_draft(SavedCvEntry::History {
                        anchor: &anchor,
                        document: &receipt.document,
                    })
                    .is_err()
            );
            anchor.goal_id =
                Uuid::parse_str(&hidden.binding.scope.context.selection.goal_id).unwrap();
            let history = SavedCvEntry::History {
                anchor: &anchor,
                document: &receipt.document,
            };
            let materials = root.join(crate::campaign_materials::FILE);
            let documents = root.join("career-documents.sqlite3");
            let sql = match damage {
                "marker" => "UPDATE material_reviews SET save_attempted=0 WHERE operation=?",
                "claim" => "DELETE FROM cv_draft_file_claims WHERE operation=?",
                "draft" => {
                    "UPDATE cv_draft_file_claims SET draft='00000000-0000-4000-8000-000000000001' WHERE operation=?"
                }
                "digest" => {
                    "UPDATE cv_draft_file_claims SET review_digest=lower(hex(zeroblob(32))) WHERE operation=?"
                }
                "root" => "DELETE FROM material_reviews WHERE operation=?",
                "review" => {
                    "UPDATE material_reviews SET docx=zeroblob(length(docx)) WHERE operation=?"
                }
                "document" => "DELETE FROM document_versions WHERE operation=?",
                "bytes" => {
                    "UPDATE document_versions SET bytes=zeroblob(length(bytes)) WHERE operation=?"
                }
                _ => unreachable!(),
            };
            let database = if matches!(damage, "document" | "bytes") {
                &documents
            } else {
                &materials
            };
            let id = if damage == "root" {
                original.root.operation_id
            } else {
                file.revision.operation_id
            };
            assert_eq!(
                Connection::open(database)
                    .unwrap()
                    .execute(sql, [id.to_string()])
                    .unwrap(),
                1
            );
            let paths = [
                materials,
                documents,
                root.join("saved-cv-inspection-custody.sqlite3"),
            ];
            let unchanged = paths.each_ref().map(|path| fs::read(path).unwrap());
            let observed = check_file(root, file.clone());
            if damage == "document" {
                let pending = observed.unwrap();
                assert!(pending.document.is_none() && pending.origin.is_none());
                assert!(matches!(
                    save_file(&reviews, root, file),
                    Err(Error::WriteOutcomeUnknown)
                ));
            } else {
                assert!(observed.is_err(), "{damage}");
                assert!(save_file(&reviews, root, file).is_err(), "{damage}");
            }
            for candidate in [history, entry] {
                assert!(profile.prepare_saved_draft(candidate).is_err(), "{damage}");
            }
            assert_eq!(
                paths.each_ref().map(|path| fs::read(path).unwrap()),
                unchanged
            );
        }
    });
}

#[test]
fn equal_panta_files_rejoin_only_the_exact_claim_and_historical_adoption() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let profile =
            InspectionProfile::provision_new(&directory.path().join("synthetic")).unwrap();
        let root = profile.root();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::retained_panta(root, goal_id).await;
        let reviews = Reviews::default();
        let original = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let save = |view: &DraftView| {
            let file = export(view);
            present_file(&reviews, root, file.clone()).unwrap();
            save_file(&reviews, root, file).unwrap()
        };
        let earlier = save(&original);
        let historical = exact_historical_file(&profile, &earlier).unwrap();
        let target = &original.head.order[1];
        let hidden = membership_save(root, &original, omit(&original, target));
        let returned = membership_save(
            root,
            &hidden,
            restore(&hidden, target, original.head.order.clone()),
        );
        let later = save(&returned);
        assert_eq!(
            read_saved_bytes(root, &earlier),
            read_saved_bytes(root, &later)
        );
        assert_ne!(
            earlier.document.file_version_id,
            later.document.file_version_id
        );
        assert_ne!(earlier.revision, later.revision);
        let newer = exact_historical_file(&profile, &later).unwrap();
        assert_eq!(newer.adoption, historical.adoption);
        assert_ne!(newer.version.binding(), historical.version.binding());
        for (old, other) in [(&earlier, &later), (&later, &earlier)] {
            let anchor = HistoryAnchor {
                goal_id,
                review: old.revision.clone(),
            };
            assert!(
                profile
                    .prepare_saved_draft(SavedCvEntry::History {
                        anchor: &anchor,
                        document: &other.document
                    })
                    .is_err()
            );
        }
        let again = exact_historical_file(&profile, &earlier).unwrap();
        assert_eq!(historical.version.binding(), again.version.binding());
        let evidence = root.join("campaigns.sqlite3");
        let unavailable = root.join("unavailable-adoption");
        fs::rename(&evidence, &unavailable).unwrap();
        assert!(
            profile
                .prepare_saved_draft(SavedCvEntry::Receipt(&later))
                .is_err()
        );
        assert_eq!(
            check_file(root, export(&returned))
                .unwrap()
                .document
                .as_ref(),
            Some(&later.document)
        );
        fs::rename(&unavailable, &evidence).unwrap();
        assert_eq!(
            exact_historical_file(&profile, &later).unwrap().adoption,
            historical.adoption
        );
    });
}

#[test]
fn equal_restored_bytes_keep_the_prior_packet_and_cannot_reuse_its_approval() {
    use crate::campaign_document_packet::{
        self as packet, Member, Role,
        saved_cv::{CompareLookup, Lookup},
    };
    tauri::async_runtime::block_on(async {
        for approve_before_edit in [true, false] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal = goal(root);
            let adoption = draft_order_fixture::current_campaign(root, goal, "42").await;
            let Scope::Campaign(campaign) = adoption.scope else {
                unreachable!()
            };
            let reviews = Reviews::default();
            let cv = reviewed_synthetic_cv(root, &adoption, &reviews);
            let letter = reviews
                .review(
                    root,
                    material(
                        &adoption,
                        Kind::Letter,
                        vec![fact(root, "Checked the shipping labels.")],
                    ),
                )
                .unwrap();
            let earlier = reviews.save(root, &cv.operation).unwrap();
            let letter = reviews.save(root, &letter.operation).unwrap();
            let member = |role, file: &crate::career_documents::StoredDocument| Member {
                role,
                file_version_id: file.file_version_id.clone(),
                filename: file.filename.clone(),
                content_digest: file.content_digest.clone(),
            };
            let packets = packet::Reviews::default();
            let create = |file| {
                packets.review(
                    root,
                    campaign,
                    adoption.assessment,
                    &adoption.selection,
                    &[member(Role::Cv, file), member(Role::CoverLetter, &letter)],
                )
            };
            let selected_packet = packets
                .save(root, &create(&earlier).unwrap().operation)
                .unwrap();
            let documents = read_packet_documents(root, &selected_packet);
            let prior = approve_before_edit.then(|| EarlierPacket {
                receipt: selected_packet.clone(),
                documents: documents.clone(),
                consent: crate::goal_agent::tests::approve_synthetic_campaign_packet(
                    root,
                    &goal.to_string(),
                    campaign,
                    adoption.assessment,
                    selected_packet.operation.clone(),
                ),
            });

            let original = selected(root, &cv);
            let target = &original.head.order[1];
            let hidden = membership_save(root, &original, omit(&original, target));
            let returned = membership_save(
                root,
                &hidden,
                restore(&hidden, target, original.head.order.clone()),
            );
            assert_eq!(returned.review.content_digest, earlier.content_digest);
            assert_ne!(original.head.operation, returned.head.operation);
            let file = export(&returned);
            present_file(&reviews, root, file.clone()).unwrap();
            let later = save_file(&reviews, root, file.clone()).unwrap();
            assert_ne!(later.document.file_version_id, earlier.file_version_id);
            assert_eq!(later.document.content_digest, earlier.content_digest);
            assert_eq!(
                read_saved_bytes(root, &later),
                lookup_in_test(root, &cv.operation).bytes
            );
            assert_eq!(
                reviews.check(root, &cv.operation).unwrap().as_ref(),
                Some(&earlier)
            );
            let unchanged = fs::read(root.join("career-documents.sqlite3")).unwrap();
            let reviewed = create(&later.document).unwrap();
            let restored_members = [
                member(Role::Cv, &later.document),
                member(Role::CoverLetter, &letter),
            ];
            assert_eq!(reviewed.state, packet::State::Reviewed);
            assert_ne!(reviewed.operation, selected_packet.operation);
            assert_eq!(reviewed.members(), restored_members.as_slice());
            assert_eq!(json!(reviewed)["binding"]["localPreparation"], "edited_cv");
            assert!(
                json!(selected_packet)["binding"]
                    .get("localPreparation")
                    .is_none()
            );

            let reopened = packet::Reviews::default();
            assert!(reopened.save(root, &reviewed.operation).is_err());
            assert_eq!(
                reopened.present(root, &reviewed.operation).unwrap(),
                reviewed
            );
            let restored = reopened.save(root, &reviewed.operation).unwrap();
            assert!(restored.belongs_to(goal, campaign, adoption.assessment));
            assert_eq!(restored.operation, reviewed.operation);
            assert_eq!(restored.members(), restored_members.as_slice());
            assert_eq!(json!(restored)["binding"], json!(reviewed)["binding"]);
            assert_eq!(
                packet::check(root, &restored.operation).unwrap().as_ref(),
                Some(&restored)
            );
            assert_eq!(read_packet_documents(root, &restored), documents);

            let reference = |packet: &packet::Receipt| {
                json!({
                    "packet": packet, "memberIndex": 0,
                    "entry": {"goalId": goal, "campaignId": campaign, "vacancyId": packet.selection().vacancy_id}
                })
            };
            let read = |reference: &serde_json::Value| {
                json!(
                    Lookup::parse("main", &json!({"input":reference}))
                        .unwrap()
                        .read(root)
                )
            };
            let restored_reference = reference(&restored);
            let restored_read = read(&restored_reference);
            assert_eq!(restored_read["state"], "confirmed");
            assert_eq!(restored_read["reference"], restored_reference);
            let restored_review = &restored_read["review"];
            assert_eq!(restored_review["operation"], json!(later.revision));
            assert_eq!(restored_review["document"], json!(later.document));
            assert_eq!(
                restored_review["draft"]["packetSections"],
                json!({
                    "draftId": returned.binding.draft_id, "root": original.root
                })
            );
            assert!(restored_review["draft"].get("sectionMembership").is_none());
            let ordinary_read = read(&reference(&selected_packet));
            assert_eq!(ordinary_read["state"], "confirmed");
            assert_eq!(ordinary_read["review"]["operation"], json!(cv.operation));
            assert_eq!(ordinary_read["review"]["document"], json!(earlier));
            assert!(
                ordinary_read["review"]["draft"]
                    .get("packetSections")
                    .is_none()
            );

            let compare = |document: &serde_json::Value| {
                let request = json!({"input": {
                    "reference": restored_reference,
                    "material": {"operation": restored_review["operation"], "document": document}
                }});
                json!(CompareLookup::parse("main", &request).unwrap().read(root))
            };
            let words = compare(&restored_review["document"]);
            assert_eq!(words["state"], "matches");
            assert_eq!(&words["review"], restored_review);
            assert_eq!(
                compare(&ordinary_read["review"]["document"]),
                json!({
                    "state": "unavailable", "reason": "file_unconfirmed"
                })
            );

            packet::with_scope(
                root,
                adoption.scope,
                adoption.assessment,
                |eligibility, observation| {
                    let claim = |receipt: &packet::Receipt| {
                        packet::verify_for_claim(
                            root,
                            campaign,
                            &receipt.operation,
                            eligibility,
                            observation,
                        )
                    };
                    let delegate = |cv: &Member| {
                        packet::bind_delegated(
                            root,
                            campaign,
                            eligibility,
                            observation,
                            &adoption.selection,
                            cv,
                        )
                    };
                    assert_eq!(claim(&selected_packet).unwrap().0, selected_packet);
                    assert_eq!(delegate(&selected_packet.members()[0]).unwrap().2.len(), 1);
                    assert!(claim(&restored).is_err());
                    assert!(delegate(&restored.members()[0]).is_err());
                    Ok(())
                },
            )
            .unwrap();
            if let Some(prior) = prior {
                assert_earlier_packet(root, &prior);
                save_fixture(root, "earlier-packet.json", &prior);
                save_fixture(root, "file-input.json", &file);
                succeeded(child(root, "read-earlier-packet"));
            } else {
                // Use the ordinary packet's binding with the restored file in this
                // separate fixture to exercise the independent crossed approval guard.
                let crossed = packet::retain_equal_byte_member_for_approval_fixture(
                    root,
                    &selected_packet,
                    member(Role::Cv, &later.document),
                );
                crate::goal_agent::tests::assert_synthetic_approval_holds_equal_byte_authored_file(
                    root,
                    &goal.to_string(),
                    campaign,
                    adoption.assessment,
                    selected_packet.operation.clone(),
                    crossed.operation,
                );
            }
            assert_eq!(read_packet_documents(root, &selected_packet), documents);
            assert_eq!(
                packet::check(root, &selected_packet.operation)
                    .unwrap()
                    .as_ref(),
                Some(&selected_packet)
            );
            assert_eq!(
                fs::read(root.join("career-documents.sqlite3")).unwrap(),
                unchanged
            );
        }
    });
}
