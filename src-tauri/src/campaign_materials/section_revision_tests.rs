use super::*;

pub(super) async fn reviewed_sections(root: &Path, panta: bool) -> DraftView {
    let goal = goal(root);
    let adoption = if panta {
        draft_order_fixture::retained_panta(root, goal).await
    } else {
        draft_order_fixture::current_campaign(root, goal, "42").await
    };
    let words = format!("{REPEATED}\n\n{REPEATED}");
    let facts = vec![
        fact(root, "Hospitality at night shift."),
        fact(root, &words),
        fact(root, &words),
        fact(root, "Trainer at day shift."),
    ];
    let review = Reviews::default()
        .review(root, material(&adoption, Kind::Cv, facts))
        .unwrap();
    let original = selected(root, &review);
    author_occurrence(root, &original, &original.head.order[1], 2, PROJECT_WORDS)
}

fn previous_order(view: &DraftView) -> StageInput {
    let previous = view.previous.as_ref().unwrap();
    let mut input = request(view, previous.order.clone());
    input.intent = OrderIntent::Restore {
        revision: previous.operation.clone(),
    };
    input
}

fn saved_words(view: &DraftView) -> Vec<&str> {
    view.review
        .draft
        .paragraphs
        .iter()
        .map(|row| row.text.as_str())
        .collect()
}

fn change_membership(view: &DraftView, target: &FactReference, returning: bool) -> StageInput {
    if returning {
        let mut order = view.head.order.clone();
        order.insert(1, target.clone());
        restore(view, target, order)
    } else {
        omit(view, target)
    }
}

fn inventory_input(view: &DraftView, inventory: &FactReference) -> wording::ReviewInput {
    let mut input = wording_input(view, INVENTORY_WORDS);
    input.target.fact_id.clone_from(&inventory.id);
    input.target.fact_revision.clone_from(&inventory.revision);
    input.target.emitted_ordinal = 1;
    input
}

fn pending_advice(root: &Path, pending: &OrderSave, expected: &DraftView) {
    let file = root.join(crate::campaign_materials::FILE);
    let unchanged = fs::read(&file).unwrap();
    let check = observe(root, pending, None);
    assert_eq!(check.save.as_ref(), Some(pending));
    assert!(matches!(check.observation, Observation::Observed));
    let advisory = check.advisory.unwrap();
    assert_eq!(advisory.head.as_ref(), Some(&expected.head));
    assert!(matches!(advisory.evidence, SourceEligibility::Current));
    let anchor = HistoryAnchor {
        goal_id: Uuid::parse_str(&expected.binding.scope.context.selection.goal_id).unwrap(),
        review: expected.root.clone(),
    };
    let historical = observe(root, pending, Some(anchor));
    assert_eq!(historical.save.as_ref(), Some(pending));
    assert!(historical.advisory.is_none());
    assert_eq!(fs::read(file).unwrap(), unchanged);
}

#[test]
fn moving_survivors_and_restoring_the_previous_order_keep_every_hidden_occurrence() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let original = reviewed_sections(root, panta).await;
            let refs = &original.head.order;
            let (hospitality, project, inventory, training) =
                (&refs[0], &refs[1], &refs[2], &refs[3]);
            let edited = author_occurrence(root, &original, inventory, 1, INVENTORY_WORDS);
            let omitted = membership_save(root, &edited, omit(&edited, project));
            let before = material_counts(root);
            let desired = vec![inventory.clone(), training.clone(), hospitality.clone()];
            let move_request = request(&omitted, desired.clone());
            let moved = stage(root, move_request.clone()).unwrap();
            assert_eq!(stage(root, move_request.clone()).unwrap(), moved);
            pending_advice(root, &moved, &omitted);
            let mut conflict = move_request.clone();
            conflict.order.reverse();
            assert!(matches!(stage(root, conflict), Err(Error::RequestConflict)));
            assert!(matches!(
                save_at_commit(root, save_input(&moved), || i64::MAX),
                Err(Error::StaleEvidence)
            ));
            assert_eq!(material_counts(root), before);
            let settled = settle(root, &moved).unwrap();
            let current = reopen(root, &original);
            assert_eq!(current.head.order, desired);
            assert_eq!(
                current.head.authored_wording_digest,
                omitted.head.authored_wording_digest
            );
            assert_eq!(
                saved_words(&current),
                [
                    "Synthetic warehouse role",
                    INVENTORY_WORDS,
                    REPEATED,
                    "Trainer at day shift.",
                    "Hospitality at night shift."
                ]
            );
            assert_eq!(
                material_counts(root),
                (before.0 + 1, before.1 + 1, before.2)
            );
            let undone = membership_save(root, &current, previous_order(&current));
            assert_eq!(undone.head.order, omitted.head.order);
            assert_eq!(
                undone.review.draft.section_membership,
                omitted.review.draft.section_membership
            );
            assert_eq!(saved_words(&undone), saved_words(&omitted));
            let redone = membership_save(root, &undone, previous_order(&undone));
            let reviewed = vec![
                inventory.clone(),
                project.clone(),
                training.clone(),
                hospitality.clone(),
            ];
            let restored = membership_save(root, &redone, restore(&redone, project, reviewed));
            assert_restored_paragraphs(&restored, inventory, project);
            let again = stage(root, request(&restored, restored.head.order.clone())).unwrap();
            assert!(
                matches!(settle(root, &again).unwrap().outcome, SaveOutcome::Unchanged { revision } if revision == restored.head)
            );
            let mut desired = restored.head.order.clone();
            desired.reverse();
            let all_visible = membership_save(root, &restored, request(&restored, desired.clone()));
            assert_eq!(all_visible.head.order, desired);
            assert!(all_visible.review.draft.section_membership.is_some());
            assert_eq!(settle(root, &moved).unwrap(), settled);
            assert_eq!(stage(root, move_request).unwrap(), settled);
            assert_eq!(reopen(root, &original).head, all_visible.head);
            assert_eq!(material_counts(root).2, before.2);
        }
    });
}

#[test]
fn a_wording_edit_on_an_included_sibling_keeps_the_omitted_multiline_edit_and_exact_receipt() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let original = reviewed_sections(root, panta).await;
            let refs = &original.head.order;
            let (hospitality, project, inventory, training) =
                (&refs[0], &refs[1], &refs[2], &refs[3]);
            let omitted = membership_save(root, &original, omit(&original, project));
            let before = material_counts(root);
            let mut input = wording_input(&omitted, INVENTORY_WORDS);
            input.target.fact_id.clone_from(&project.id);
            input.target.fact_revision.clone_from(&project.revision);
            assert!(matches!(
                wording::review(root, input.clone()),
                Err(Error::StaleEvidence)
            ));
            input.target.fact_id.clone_from(&inventory.id);
            input.target.fact_revision.clone_from(&inventory.revision);
            input.target.emitted_ordinal = 1;
            let review = wording::review(root, input).unwrap();
            let receipt = wording_key(&review);
            let pending = wording::stage(root, approved_wording(&review)).unwrap();
            assert_eq!(wording::check(root, &receipt).unwrap(), Some(pending));
            assert_eq!(material_counts(root), before);
            let committed = wording::commit(root, receipt.clone()).unwrap();
            let edited = reopen(root, &original);
            assert_eq!(omitted.head.order, edited.head.order);
            assert_eq!(
                omitted.head.section_membership_digest,
                edited.head.section_membership_digest
            );
            assert_ne!(
                omitted.head.authored_wording_digest,
                edited.head.authored_wording_digest
            );
            assert_eq!(
                saved_words(&edited),
                [
                    "Synthetic warehouse role",
                    "Hospitality at night shift.",
                    INVENTORY_WORDS,
                    REPEATED,
                    "Trainer at day shift."
                ]
            );
            let proposed = vec![inventory.clone(), training.clone(), hospitality.clone()];
            let moved = membership_save(root, &edited, request(&edited, proposed));
            let reviewed = vec![
                inventory.clone(),
                project.clone(),
                training.clone(),
                hospitality.clone(),
            ];
            let restored = membership_save(root, &moved, restore(&moved, project, reviewed));
            assert_restored_paragraphs(&restored, inventory, project);
            let revised = author_occurrence(root, &restored, project, 2, "Counted every item.");
            assert_eq!(saved_words(&revised)[4], "Counted every item.");
            assert_eq!(saved_words(&revised)[1], INVENTORY_WORDS);
            assert_eq!(wording::commit(root, receipt.clone()).unwrap(), committed);
            assert_eq!(wording::check(root, &receipt).unwrap(), Some(committed));
            assert_eq!(
                material_counts(root),
                (before.0 + 4, before.1 + 4, before.2)
            );
        }
    });
}

#[test]
fn pending_section_changes_compete_with_reorder_and_wording_then_reapply_only_to_the_winner() {
    tauri::async_runtime::block_on(async {
        for (panta, returning) in [(false, false), (false, true), (true, false), (true, true)] {
            for winner in ["order", "words", "membership"] {
                let directory = tempfile::tempdir().unwrap();
                let root = directory.path();
                let original = reviewed_sections(root, panta).await;
                let [_, project, inventory, training] = original.head.order.as_slice() else {
                    unreachable!()
                };
                let omitted = membership_save(root, &original, omit(&original, project));
                let target = if returning { project } else { training };
                let choice = change_membership(&omitted, target, returning);
                let before = material_counts(root);
                let absent = check(
                    root,
                    CheckInput {
                        binding: choice.binding.clone(),
                        request_id: choice.request_id,
                        history: None,
                    },
                )
                .unwrap();
                assert!(matches!(absent.observation, Observation::Unobserved));
                let pending = stage(root, choice.clone()).unwrap();
                assert_eq!(stage(root, choice.clone()).unwrap(), pending);
                pending_advice(root, &pending, &omitted);
                let reversed = omitted.head.order.iter().rev().cloned().collect();
                let movement = stage(root, request(&omitted, reversed)).unwrap();
                let words = wording::review(root, inventory_input(&omitted, inventory)).unwrap();
                let wording_receipt = wording::stage(root, approved_wording(&words)).unwrap();
                let key = wording_key(&words);
                assert_eq!(material_counts(root), before);
                match winner {
                    "order" => {
                        settle(root, &movement).unwrap();
                    }
                    "words" => {
                        wording::commit(root, key.clone()).unwrap();
                    }
                    _ => {
                        settle(root, &pending).unwrap();
                    }
                }
                let current = reopen(root, &original);
                assert_eq!(current.head.ordinal, omitted.head.ordinal + 1);
                if winner != "words" {
                    assert!(matches!(
                        wording::commit(root, key.clone()),
                        Err(Error::StaleParent)
                    ));
                    assert_eq!(wording::check(root, &key).unwrap(), Some(wording_receipt));
                }
                if winner != "order" {
                    assert!(matches!(settle(root, &movement), Err(Error::StaleParent)));
                    pending_advice(root, &movement, &current);
                }
                assert_eq!(
                    material_counts(root),
                    (before.0 + 1, before.1 + 1, before.2)
                );
                if winner == "membership" {
                    assert_eq!(
                        settle(root, &pending).unwrap(),
                        stage(root, choice).unwrap()
                    );
                    assert_eq!(reopen(root, &original).head, current.head);
                    continue;
                }
                pending_advice(root, &pending, &current);
                assert!(matches!(settle(root, &pending), Err(Error::StaleParent)));
                assert_eq!(stage(root, choice.clone()).unwrap(), pending);
                let fresh = change_membership(&current, target, returning);
                let mut crossed = fresh.clone();
                crossed.request_id = choice.request_id;
                assert!(matches!(stage(root, crossed), Err(Error::RequestConflict)));
                assert_eq!(reopen(root, &original).head, current.head);
                let applied = membership_save(root, &current, fresh);
                assert_eq!(applied.head.parent.as_ref(), Some(&current.head.operation));
                assert_eq!(applied.head.order.contains(target), returning);
                assert_eq!(
                    saved_words(&applied).contains(&INVENTORY_WORDS),
                    winner == "words"
                );
                assert_eq!(saved_words(&applied).contains(&PROJECT_WORDS), returning);
                pending_advice(root, &pending, &applied);
                assert!(matches!(settle(root, &pending), Err(Error::StaleParent)));
                assert_eq!(
                    material_counts(root),
                    (before.0 + 2, before.1 + 2, before.2)
                );
            }
        }
    });
}

#[test]
fn changing_a_hidden_source_holds_both_the_pending_move_and_fresh_wording() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let original = reviewed_sections(root, true).await;
        let [_, project, inventory, _] = original.head.order.as_slice() else {
            unreachable!()
        };
        let omitted = membership_save(root, &original, omit(&original, project));
        assert!(matches!(
            stage(root, previous_order(&omitted)).unwrap().outcome,
            SaveOutcome::Refused {
                reason: Refusal::InvalidOrder | Refusal::InvalidRestore
            }
        ));
        let pending = stage(
            root,
            request(&omitted, omitted.head.order.iter().rev().cloned().collect()),
        )
        .unwrap();
        let wording = wording::review(root, inventory_input(&omitted, inventory)).unwrap();
        let admitted = wording::stage(root, approved_wording(&wording)).unwrap();
        let before = material_counts(root);
        reconfirm_same_words(root, &original, project);
        assert!(matches!(settle(root, &pending), Err(Error::StaleEvidence)));
        assert!(matches!(
            wording::commit(root, wording_key(&wording)),
            Err(Error::StaleEvidence)
        ));
        assert!(matches!(
            wording::review(root, inventory_input(&omitted, inventory)),
            Err(Error::StaleEvidence)
        ));
        assert!(matches!(
            stage(root, request(&omitted, omitted.head.order.clone())),
            Err(Error::StaleEvidence)
        ));
        assert!(matches!(
            observe(root, &pending, None).advisory.unwrap().evidence,
            SourceEligibility::StaleEvidence
        ));
        assert_eq!(
            wording::check(root, &wording_key(&wording)).unwrap(),
            Some(admitted)
        );
        assert_eq!(material_counts(root), before);
        assert_eq!(reopen(root, &original).head, omitted.head);
    });
}

#[test]
fn historical_membership_words_require_their_own_completed_approval() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let original = reviewed_sections(root, false).await;
        let [_, project, inventory, _] = original.head.order.as_slice() else {
            unreachable!()
        };
        let omitted = membership_save(root, &original, omit(&original, project));
        let review = wording::review(root, inventory_input(&omitted, inventory)).unwrap();
        let key = wording_key(&review);
        wording::stage(root, approved_wording(&review)).unwrap();
        let committed = wording::commit(root, key.clone()).unwrap();
        let current = reopen(root, &original);
        let next = membership_save(
            root,
            &current,
            request(&current, current.head.order.iter().rev().cloned().collect()),
        );
        let material = root.join(crate::campaign_materials::FILE);
        let before = fs::read(&material).unwrap();
        for change in [
            "DELETE FROM cv_wording_saves WHERE request=?1",
            "UPDATE cv_wording_saves SET outcome='{\"state\":\"pending\"}' WHERE request=?1",
            "UPDATE cv_wording_saves SET review_digest=lower(hex(zeroblob(32))) WHERE request=?1",
        ] {
            let result: Result<(), Error> = write(root, |db| {
                assert_eq!(db.execute(change, [key.request_id.to_string()]).unwrap(), 1);
                assert!(lookup_in(db, &current.head.operation).is_err());
                assert!(lookup_in(db, &next.head.operation).is_err());
                assert!(lookup_in(db, &omitted.head.operation)?.is_some());
                Err(Error::ReviewUnavailable)
            });
            assert!(matches!(result, Err(Error::ReviewUnavailable)));
        }
        assert_eq!(wording::check(root, &key).unwrap(), Some(committed));
        assert_eq!(fs::read(&material).unwrap(), before);
    });
}
