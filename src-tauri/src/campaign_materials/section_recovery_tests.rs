use super::*;

const ROOT: &str = "KAREERO_SECTION_REPLY_TEST_ROOT";
const PHASE: &str = "KAREERO_SECTION_REPLY_TEST_PHASE";

#[test]
fn interrupted_reply() {
    let Some(root) = std::env::var_os(ROOT) else {
        return;
    };
    let root = Path::new(&root);
    let choice: StageInput = load_fixture(root, "section-request.json");
    match std::env::var(PHASE).unwrap().as_str() {
        "before admission" => {
            // Hold a reader through the writer's final lock upgrade. The insert is visible
            // inside its own transaction and cannot become a durable admission.
            let db = std::rc::Rc::new(
                Connection::open(root.join(crate::campaign_materials::FILE)).unwrap(),
            );
            let reader = db.clone();
            let id = choice.request_id.to_string();
            let count = "SELECT count(*) FROM cv_order_saves WHERE request=?";
            observe_next_commit(root, move |tx, _| {
                assert_eq!(
                    tx.query_row(count, [&id], |r| r.get::<_, u32>(0)).unwrap(),
                    1
                );
                reader.execute_batch("BEGIN").unwrap();
                assert_eq!(
                    reader
                        .query_row(count, [&id], |r| r.get::<_, u32>(0))
                        .unwrap(),
                    0
                );
            });
            let result = stage(root, choice);
            assert!(!db.is_autocommit());
            assert!(
                matches!(result, Err(Error::WriteOutcomeUnknown)),
                "{result:?}"
            );
        }
        "after admission" => {
            assert_eq!(stage(root, choice).unwrap().outcome, SaveOutcome::Pending);
        }
        "after commit" => {
            let pending: OrderSave = load_fixture(root, "order-request.json");
            assert_eq!(pending.request, choice);
            assert!(matches!(
                settle(root, &pending).unwrap().outcome,
                SaveOutcome::Committed { .. }
            ));
        }
        _ => panic!("unexpected interruption"),
    }
    // The next reader receives neither the result nor a handle to this process.
    std::process::exit(23);
}

fn interrupt(root: &Path, phase: &str) {
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "campaign_materials::draft_order::tests::section_restore::section_recovery::interrupted_reply"])
        .env(ROOT, root).env(PHASE, phase).output().unwrap();
    assert_eq!(
        result.status.code(),
        Some(23),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
}

fn recover_interrupted_change(root: &Path, parent: &DraftView, choice: StageInput) -> DraftView {
    let path = root.join(crate::campaign_materials::FILE);
    let initial = material_counts(root);
    let anchor = HistoryAnchor {
        goal_id: Uuid::parse_str(&parent.binding.scope.context.selection.goal_id).unwrap(),
        review: parent.head.operation.clone(),
    };
    let inspect = |history| {
        check(
            root,
            CheckInput {
                binding: choice.binding.clone(),
                request_id: choice.request_id,
                history,
            },
        )
        .unwrap()
    };
    let first = fs::read(&path).unwrap();
    save_fixture(root, "section-request.json", &choice);
    interrupt(root, "before admission");
    for unseen in [inspect(None), inspect(Some(anchor.clone()))] {
        assert!(matches!(unseen.observation, Observation::Unobserved));
        assert!(unseen.save.is_none() && unseen.advisory.is_none());
    }
    assert_eq!(fs::read(&path).unwrap(), first);

    interrupt(root, "after admission");
    let admitted = fs::read(&path).unwrap();
    let result = inspect(None);
    assert!(matches!(result.observation, Observation::Observed));
    let pending = result.save.unwrap();
    assert_eq!(pending.request, choice);
    assert_eq!(pending.outcome, SaveOutcome::Pending);
    assert_eq!(pending.payload_digest, key(&choice).unwrap());
    let advisory = result.advisory.unwrap();
    assert_eq!(advisory.head.as_ref(), Some(&parent.head));
    assert!(matches!(advisory.evidence, SourceEligibility::Current));
    let past = inspect(Some(anchor.clone()));
    assert!(past.advisory.is_none());
    assert_eq!(past.save.as_ref(), Some(&pending));
    assert_eq!(stage(root, choice.clone()).unwrap(), pending);
    let mut wrong_payload = save_input(&pending);
    wrong_payload.payload_digest = "a".repeat(64);
    assert!(matches!(
        save(root, wrong_payload),
        Err(Error::RequestConflict)
    ));
    let mut crossed = choice.clone();
    crossed.intent = OrderIntent::Reorder;
    assert!(matches!(stage(root, crossed), Err(Error::RequestConflict)));
    for field in [
        "goal",
        "draft",
        "assessment",
        "entry",
        "selection",
        "publication",
    ] {
        let mut input = save_input(&pending);
        let context = &mut input.binding.scope.context;
        match field {
            "goal" => context.selection.goal_id = Uuid::new_v4().to_string(),
            "draft" => input.binding.draft_id = Uuid::new_v4(),
            "assessment" => context.assessment_id = Uuid::new_v4(),
            "entry" => std::mem::swap(&mut context.campaign_id, &mut context.panta_context_id),
            "selection" => context.selection.revision = "e".repeat(64),
            "publication" => input.binding.scope.publication.verification_id = Uuid::new_v4(),
            _ => unreachable!(),
        }
        let wrong = check(
            root,
            CheckInput {
                binding: input.binding.clone(),
                request_id: choice.request_id,
                history: Some(anchor.clone()),
            },
        )
        .unwrap();
        assert!(wrong.save.is_none() && wrong.advisory.is_none());
        assert!(matches!(save(root, input), Err(Error::ReviewUnavailable)));
    }
    assert_eq!(fs::read(&path).unwrap(), admitted);
    assert_eq!(material_counts(root), initial);

    save_fixture(root, "order-request.json", &pending);
    {
        let mut db = Connection::open(&path).unwrap();
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();
        tx.execute("UPDATE cv_drafts SET head=?", [Uuid::new_v4().to_string()])
            .unwrap();
        succeeded(child(root, "observe"));
        tx.rollback().unwrap();
    }
    assert_eq!(inspect(None).save.as_ref(), Some(&pending));
    assert_eq!(fs::read(&path).unwrap(), admitted);
    interrupt(root, "after commit");
    let committed = fs::read(&path).unwrap();
    let current = reopen(root, parent);
    let terminal = inspect(Some(anchor));
    assert!(terminal.advisory.is_none());
    let outcome = terminal.save.unwrap();
    assert_eq!(outcome.request, choice);
    assert_eq!(outcome.payload_digest, pending.payload_digest);
    assert_eq!(
        outcome.outcome,
        SaveOutcome::Committed {
            revision: current.head.clone()
        }
    );
    assert_eq!(inspect(None).save.as_ref(), Some(&outcome));
    assert_eq!(settle(root, &pending).unwrap(), outcome);
    assert_eq!(current.head.parent.as_ref(), Some(&parent.head.operation));
    assert_eq!(current.head.ordinal, parent.head.ordinal + 1);
    assert_eq!(current.head.order, choice.order);
    assert_eq!(
        material_counts(root),
        (initial.0 + 1, initial.1 + 1, initial.2)
    );
    assert_eq!(fs::read(&path).unwrap(), committed);
    current
}

#[test]
fn omission_and_restore_recover_only_the_original_admission_and_exact_result() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal = goal(root);
            let adoption = if panta {
                draft_order_fixture::retained_panta(root, goal).await
            } else {
                draft_order_fixture::current_campaign(root, goal, "42").await
            };
            let initial = selected(
                root,
                &reviewed_synthetic_cv(root, &adoption, &Reviews::default()),
            );
            let target = &initial.head.order[0];
            let hidden = recover_interrupted_change(root, &initial, omit(&initial, target));
            let mut adjusted = hidden.head.order.clone();
            adjusted.push(target.clone());
            let returned =
                recover_interrupted_change(root, &hidden, restore(&hidden, target, adjusted));
            assert_eq!(returned.requests.saves.len(), 2);
            let past = history(
                root,
                HistoryInput {
                    goal_id: goal,
                    review: initial.root,
                    before: None,
                },
            )
            .unwrap();
            assert_eq!(past.saves, returned.requests.saves);
            assert_eq!(past.saves[1], hidden.requests.saves[0]);
            assert_eq!(settle(root, &past.saves[1]).unwrap(), past.saves[1]);
            assert_eq!(material_counts(root), (3, 3, 0));
        }
    });
}

#[test]
fn pending_and_settled_section_changes_keep_their_admission_order_across_pages() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::retained_panta(root, goal_id).await;
        let original = selected(
            root,
            &reviewed_synthetic_cv(root, &adoption, &Reviews::default()),
        );
        let target = &original.head.order[0];
        let hidden = membership_save(root, &original, omit(&original, target));
        let mut expected = hidden.requests.saves.clone();
        for _ in 0..=PAGE_SIZE {
            expected
                .push(stage(root, restore(&hidden, target, original.head.order.clone())).unwrap());
        }
        expected[1] = settle(root, &expected[1]).unwrap();
        expected.reverse();
        let latest = reopen(root, &original);
        assert_eq!(latest.requests.saves, expected[..PAGE_SIZE]);
        let cursor = latest.requests.next_before.unwrap();
        assert_eq!(cursor, expected[PAGE_SIZE - 1].request.request_id);
        let path = root.join(crate::campaign_materials::FILE);
        let observed = fs::read(&path).unwrap();
        for review in [
            &original.root,
            &hidden.head.operation,
            &latest.head.operation,
        ] {
            let older = history(
                root,
                HistoryInput {
                    goal_id,
                    review: review.clone(),
                    before: Some(cursor),
                },
            )
            .unwrap();
            assert_eq!(older.saves, expected[PAGE_SIZE..]);
            assert!(older.next_before.is_none());
            let anchor = HistoryAnchor {
                goal_id,
                review: review.clone(),
            };
            for item in &older.saves {
                let recovered = observe(root, item, Some(anchor.clone()));
                assert!(recovered.advisory.is_none());
                assert_eq!(recovered.save.as_ref(), Some(item));
            }
        }
        assert!(matches!(
            settle(root, &expected[0]),
            Err(Error::StaleParent)
        ));
        assert_eq!(
            observe(root, &expected[0], None).save.as_ref(),
            Some(&expected[0])
        );
        assert_eq!(fs::read(path).unwrap(), observed);
        assert_eq!(material_counts(root), (3, 3, 0));
    });
}
