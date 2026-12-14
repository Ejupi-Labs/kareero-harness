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
    use crate::campaign_document_packet::{self as packet, Member, Role};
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
            assert!(create(&later.document).is_err());
            if let Some(prior) = prior {
                assert_earlier_packet(root, &prior);
                save_fixture(root, "earlier-packet.json", &prior);
                save_fixture(root, "file-input.json", &file);
                succeeded(child(root, "read-earlier-packet"));
            } else {
                // The ordinary review refused this member. Inject only the crossed packet
                // in a separate temporary store to exercise the independent approval guard.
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
