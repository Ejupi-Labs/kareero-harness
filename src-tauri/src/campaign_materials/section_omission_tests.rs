use super::*;
use crate::campaign_materials::{NarrativeChoice, Provenance};
use crate::career_documents::{DocumentMember, DocumentOrigin, DocumentStore, inspect};

fn omission(view: &DraftView, target: &FactReference) -> StageInput {
    let order = view
        .head
        .order
        .iter()
        .filter(|source| *source != target)
        .cloned()
        .collect();
    let mut input = request(view, order);
    input.intent = OrderIntent::OmitSection {
        target: target.clone(),
    };
    input
}

#[test]
fn omission_saves_every_authored_target_occurrence_and_preserves_survivors_and_previous_file() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let (original, parent, earlier_file) =
            section_membership_reads::saved_wording_and_order(root).await;
        let target = &original.head.order[0];
        let sibling = &original.head.order[1];
        let before = material_counts(root);
        let document_store = root.join("career-documents.sqlite3");
        let documents_before = fs::read(&document_store).unwrap();
        let read_earlier = || {
            DocumentStore::new(root)
                .read_verified_members(&[DocumentMember {
                    file_version_id: earlier_file.document.file_version_id.clone(),
                    filename: earlier_file.document.filename.clone(),
                    content_digest: earlier_file.document.content_digest.clone(),
                }])
                .unwrap()
                .pop()
                .unwrap()
        };
        let earlier = read_earlier();
        assert_eq!(
            earlier.origin,
            DocumentOrigin::Generated {
                review_operation: parent.head.operation.operation_id.to_string(),
                review_digest: parent.head.operation.review_digest.clone(),
            }
        );
        assert_eq!(
            earlier.bytes,
            crate::campaign_materials::docx(&parent.review.draft).unwrap()
        );
        let request = omission(&parent, target);
        let pending = stage(root, request.clone()).unwrap();
        assert_eq!(pending.outcome, SaveOutcome::Pending);
        assert_eq!(reopen(root, &original).head, parent.head);
        assert_eq!(material_counts(root), before);
        assert!(matches!(
            observe(root, &pending, None).advisory.unwrap().evidence,
            SourceEligibility::Current
        ));
        // A current source at admission still needs live authority at the final write.
        assert!(matches!(
            save_at_commit(root, save_input(&pending), || i64::MAX),
            Err(Error::StaleEvidence)
        ));
        assert_eq!(material_counts(root), before);
        assert_eq!(reopen(root, &original).head, parent.head);
        let committed = settle(root, &pending).unwrap();
        let SaveOutcome::Committed { revision } = &committed.outcome else {
            panic!("expected an omission revision")
        };
        let latest = reopen(root, &original);
        assert_eq!(&latest.head, revision);
        assert_eq!(latest.head.order, request.order);
        assert_eq!(latest.previous.as_ref(), Some(&parent.head));
        assert_eq!(
            latest
                .review
                .draft
                .paragraphs
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>(),
            [
                "Synthetic warehouse role",
                "Checked the shift log.",
                "Checked the deliveries.",
                "Checked the deliveries."
            ]
        );
        for paragraph in &latest.review.draft.paragraphs[2..] {
            assert_eq!(
                paragraph.provenance,
                Provenance::Fact {
                    id: sibling.id.clone(),
                    revision: sibling.revision.clone()
                }
            );
        }
        let membership = serde_json::to_value(&latest.review.draft.section_membership).unwrap();
        let omitted = &membership["omitted"][0];
        assert_eq!(omitted["source"], json!(target));
        assert_eq!(omitted["capturedFrom"], json!(parent.head.operation));
        assert_eq!(omitted["orderAtOmission"], json!(parent.head.order));
        assert_eq!(
            omitted["effectiveParagraphs"],
            json!([
                "Checked the deliveries.",
                "Checked the deliveries before dispatch. 𐀀e\u{301}"
            ])
        );
        assert_eq!(
            latest.review.draft.authored_wording,
            parent.review.draft.authored_wording
        );
        assert_eq!(
            material_counts(root),
            (before.0 + 1, before.1 + 1, before.2)
        );
        assert_eq!(stage(root, request.clone()).unwrap(), committed);
        assert_eq!(settle(root, &pending).unwrap(), committed);
        assert_eq!(observe(root, &pending, None).save, Some(committed.clone()));
        let mut conflicting = request;
        conflicting.intent = OrderIntent::OmitSection {
            target: sibling.clone(),
        };
        assert!(matches!(
            stage(root, conflicting),
            Err(Error::RequestConflict)
        ));
        let next = stage(root, omission(&latest, sibling)).unwrap();
        let second = settle(root, &next).unwrap();
        let SaveOutcome::Committed {
            revision: second_revision,
        } = &second.outcome
        else {
            panic!("expected second omission")
        };
        let current = reopen(root, &original);
        assert_eq!(&current.head, second_revision);
        assert_eq!(current.head.order, vec![original.head.order[2].clone()]);
        let inherited = serde_json::to_value(&current.review.draft.section_membership).unwrap();
        assert_eq!(&inherited["omitted"][0], omitted);
        assert_eq!(
            inherited["omitted"][1]["orderAtOmission"],
            json!(latest.head.order)
        );
        assert_eq!(
            inherited["omitted"][1]["effectiveParagraphs"],
            json!(["Checked the deliveries.", "Checked the deliveries."])
        );
        assert_eq!(settle(root, &pending).unwrap(), committed);
        assert_eq!(
            material_counts(root),
            (before.0 + 2, before.1 + 2, before.2)
        );
        assert_eq!(
            check_file(root, export(&parent)).unwrap().document,
            Some(earlier_file.document.clone())
        );
        let earlier_again = read_earlier();
        assert_eq!(earlier_again.bytes, earlier.bytes);
        assert_eq!(earlier_again.origin, earlier.origin);
        assert_eq!(fs::read(document_store).unwrap(), documents_before);
    });
}

#[test]
fn narrative_only_omission_uses_the_provided_retained_panta_source_and_title_alone_cannot_commit() {
    tauri::async_runtime::block_on(async {
        for with_narrative in [true, false] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let adoption = draft_order_fixture::retained_panta(root, goal(root)).await;
            let source = fact(root, "Counted the stock.");
            let mut input = material(&adoption, Kind::Cv, vec![source]);
            let excerpt = "I compared the two manifests.\nI recorded the result.";
            if with_narrative {
                let supplied = inspect("work-log.txt", excerpt.as_bytes().to_vec()).unwrap();
                let file = DocumentStore::new(root)
                    .import(
                        &supplied,
                        &supplied.metadata().token,
                        &supplied.metadata().content_digest,
                        "narrative",
                        None,
                        &Uuid::new_v4().to_string(),
                    )
                    .unwrap();
                input.narrative = Some(NarrativeChoice {
                    file_version_id: file.file_version_id,
                    content_digest: file.content_digest,
                    excerpt: excerpt.into(),
                });
            }
            let reviews = Reviews::default();
            let original = selected(root, &reviews.review(root, input).unwrap());
            let file = export(&original);
            present_file(&reviews, root, file.clone()).unwrap();
            let earlier_file = save_file(&reviews, root, file.clone()).unwrap();
            let earlier_panta =
                read_historical_saved_cv(root, SavedCvEntry::Receipt(&earlier_file)).unwrap();
            let document_store = root.join("career-documents.sqlite3");
            let documents_before = fs::read(&document_store).unwrap();
            let before = material_counts(root);
            let request = omission(&original, &original.head.order[0]);
            let admitted = stage(root, request).unwrap();
            let settled = settle(root, &admitted).unwrap();
            let current = reopen(root, &original);
            if with_narrative {
                assert!(matches!(settled.outcome, SaveOutcome::Committed { .. }));
                assert!(current.head.order.is_empty());
                assert_eq!(
                    current.review.draft.request.narrative,
                    original.review.draft.request.narrative
                );
                let narrative = current.review.draft.request.narrative.as_ref().unwrap();
                assert_eq!(
                    DocumentStore::new(root)
                        .read_narrative_source(
                            &narrative.file_version_id,
                            &narrative.content_digest,
                        )
                        .unwrap(),
                    excerpt
                );
                let expected = vec![
                    current.review.draft.source.listing_title.as_str(),
                    "I compared the two manifests.",
                    "I recorded the result.",
                ];
                assert_eq!(
                    current
                        .review
                        .draft
                        .paragraphs
                        .iter()
                        .map(|p| p.text.as_str())
                        .collect::<Vec<_>>(),
                    expected
                );
                for paragraph in &current.review.draft.paragraphs[1..] {
                    assert_eq!(
                        paragraph.provenance,
                        Provenance::Narrative {
                            file_version_id: narrative.file_version_id.clone(),
                            content_digest: narrative.content_digest.clone(),
                        }
                    );
                }
                assert_eq!(
                    material_counts(root),
                    (before.0 + 1, before.1 + 1, before.2)
                );
            } else {
                assert_eq!(
                    settled.outcome,
                    SaveOutcome::Refused {
                        reason: Refusal::InsufficientContent
                    }
                );
                assert_eq!(current.head, original.head);
                assert_eq!(material_counts(root), before);
            }
            let panta_again =
                read_historical_saved_cv(root, SavedCvEntry::Receipt(&earlier_file)).unwrap();
            assert_eq!(
                panta_again.version.binding(),
                earlier_panta.version.binding()
            );
            assert_eq!(
                check_file(root, file).unwrap().document,
                Some(earlier_file.document)
            );
            assert_eq!(fs::read(document_store).unwrap(), documents_before);
            if with_narrative {
                let selected = export(&current);
                present_file(&reviews, root, selected.clone()).unwrap();
                let exported = save_file(&reviews, root, selected.clone()).unwrap();
                assert_eq!(
                    check_file(root, selected).unwrap().document,
                    Some(exported.document.clone())
                );
                let version = DocumentStore::new(root)
                    .read_verified_members(&[DocumentMember {
                        file_version_id: exported.document.file_version_id.clone(),
                        filename: exported.document.filename.clone(),
                        content_digest: exported.document.content_digest.clone(),
                    }])
                    .unwrap()
                    .pop()
                    .unwrap();
                let body = authored_docx_body(&version.bytes);
                assert!(body.contains("I compared the two manifests."));
                assert!(body.contains("I recorded the result."));
                assert!(!body.contains("Counted the stock."));
                let verified =
                    read_historical_saved_cv(root, SavedCvEntry::Receipt(&exported)).unwrap();
                assert_eq!(verified.adoption, earlier_panta.adoption);
            }
        }
    });
}

#[test]
fn subsequent_omission_rechecks_hidden_original_facts_and_rejects_repeated_or_misordered_targets() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let reviews = Reviews::default();
        let original = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let hidden = original.head.order[0].clone();
        let mut wrong_order = omission(&original, &hidden);
        wrong_order.order.reverse();
        assert_eq!(
            stage(root, wrong_order).unwrap().outcome,
            SaveOutcome::Refused {
                reason: Refusal::InvalidOrder
            }
        );
        let mut different_revision = hidden.clone();
        different_revision.revision = Uuid::new_v4().to_string();
        assert_eq!(
            stage(root, omission(&original, &different_revision))
                .unwrap()
                .outcome,
            SaveOutcome::Refused {
                reason: Refusal::InvalidOmission
            }
        );
        let first = stage(root, omission(&original, &hidden)).unwrap();
        let other_omission = stage(root, omission(&original, &original.head.order[1])).unwrap();
        let other_order = stage(
            root,
            request(
                &original,
                original.head.order.iter().rev().cloned().collect(),
            ),
        )
        .unwrap();
        settle(root, &first).unwrap();
        let winner = reopen(root, &original);
        for pending in [&other_omission, &other_order] {
            let observed = observe(root, pending, None);
            assert_eq!(observed.save.as_ref(), Some(pending));
            let advisory = observed.advisory.unwrap();
            assert_eq!(advisory.head.as_ref(), Some(&winner.head));
            assert!(matches!(advisory.evidence, SourceEligibility::Current));
            assert!(matches!(settle(root, pending), Err(Error::StaleParent)));
            assert_eq!(reopen(root, &original).head, winner.head);
        }
        assert!(matches!(
            stage(root, omission(&original, &hidden)),
            Err(Error::StaleParent)
        ));
        let parent = reopen(root, &original);
        assert_eq!(
            stage(root, omission(&parent, &hidden)).unwrap().outcome,
            SaveOutcome::Refused {
                reason: Refusal::InvalidOmission
            }
        );
        let next = stage(root, omission(&parent, &parent.head.order[0])).unwrap();
        assert!(matches!(
            observe(root, &next, None).advisory.unwrap().evidence,
            SourceEligibility::Current
        ));
        let before = material_counts(root);
        let prior = &original.review.draft.facts[0];
        let replacement = ProfileFactStore::new(root)
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: Some(prior.id.clone()),
                expected_revision: Some(prior.revision.clone()),
                kind: prior.kind.clone(),
                contribution: "Counted the new stock and entered the revised total.".into(),
                source: "Updated synthetic work log".into(),
            })
            .unwrap();
        assert!(matches!(replacement, ConfirmationResult::Committed { .. }));
        assert!(matches!(
            observe(root, &next, None).advisory.unwrap().evidence,
            SourceEligibility::StaleEvidence
        ));
        assert!(matches!(settle(root, &next), Err(Error::StaleEvidence)));
        assert!(matches!(
            stage(root, omission(&parent, &parent.head.order[1])),
            Err(Error::StaleEvidence)
        ));
        assert_eq!(material_counts(root), before);
        assert_eq!(reopen(root, &original).head, parent.head);
    });
}

#[test]
fn a_valid_large_cv_with_an_unrepresentable_omission_has_no_pending_save() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let choices = (0..32).map(|_| fact(root, "A")).collect();
        let mut input = material(&adoption, Kind::Cv, choices);
        let empty_size = crate::campaign_materials::with_fresh_material(
            root,
            &input,
            None,
            false,
            |draft, _| Ok(serde_json::to_vec(&draft).unwrap().len()),
        )
        .unwrap();
        let limit = crate::campaign_materials::RECORD_LIMIT;
        // A confirmed source's contribution is retained in the request, fact and emitted paragraph.
        let contribution = "A".repeat(1 + (limit - 500 - empty_size) / (3 * 31));
        for source in &mut input.facts[1..] {
            let confirmation = ProfileFactStore::new(root)
                .confirm(ConfirmationInput {
                    request_id: Uuid::new_v4().to_string(),
                    fact_id: Some(source.id.clone()),
                    expected_revision: Some(source.revision.clone()),
                    kind: "employment".into(),
                    contribution: contribution.clone(),
                    source: "Synthetic work log".into(),
                })
                .unwrap();
            let ConfirmationResult::Committed { current_fact, .. } = confirmation else {
                panic!("expected amended source")
            };
            source.revision = current_fact.revision;
            source.wording = current_fact.contribution;
        }
        let reviews = Reviews::default();
        let review = reviews.review(root, input).unwrap();
        let actual_size = serde_json::to_vec(&review.draft).unwrap().len();
        assert!(
            (limit - 900..=limit).contains(&actual_size),
            "original record {actual_size}"
        );
        let original = selected(root, &review);
        let request = omission(&original, &original.head.order[0]);
        let before = material_counts(root);
        assert!(matches!(
            stage(root, request.clone()),
            Err(Error::ReviewUnavailable)
        ));
        let observed = check(
            root,
            CheckInput {
                binding: request.binding,
                request_id: request.request_id,
                history: None,
            },
        )
        .unwrap();
        assert!(matches!(observed.observation, Observation::Unobserved));
        assert!(observed.save.is_none());
        assert_eq!(material_counts(root), before);
        assert_eq!(reopen(root, &original).head, original.head);
    });
}
