use super::*;
use crate::{
    campaign,
    campaign::draft_order_fixture,
    campaign_document_packet::Scope,
    campaign_materials::{FactChoice, Request, Reviews},
    goal_store::GoalStore,
    goals::CreateGoalInput,
    profile_fact_store::ProfileFactStore,
    profile_facts::{ConfirmationInput, ConfirmationResult},
    vacancy_store::VacancyStore,
};
use serde_json::json;
use std::{
    fs,
    io::{Cursor, Read},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};

fn goal(root: &Path) -> Uuid {
    let id = Uuid::new_v4();
    GoalStore::new(root)
        .create_goal(CreateGoalInput {
            id: id.to_string(),
            title: "Synthetic warehouse goal".into(),
            aim: None,
        })
        .unwrap();
    id
}

fn fact(root: &Path, contribution: &str) -> FactChoice {
    let confirmation = ConfirmationInput {
        request_id: Uuid::new_v4().to_string(),
        fact_id: None,
        expected_revision: None,
        kind: "employment".into(),
        contribution: contribution.into(),
        source: "Synthetic work log".into(),
    };
    let ConfirmationResult::Committed { current_fact, .. } =
        ProfileFactStore::new(root).confirm(confirmation).unwrap()
    else {
        panic!("expected a confirmed fact");
    };
    FactChoice {
        id: current_fact.id,
        revision: current_fact.revision,
        wording: current_fact.contribution,
    }
}

fn material(
    adoption: &draft_order_fixture::Adoption,
    kind: Kind,
    facts: Vec<FactChoice>,
) -> Request {
    let (campaign_id, panta_context_id) = match adoption.scope {
        Scope::Campaign(id) => (Some(id), None),
        Scope::Panta { context, .. } => (None, Some(context)),
    };
    Request {
        operation_id: Some(Uuid::new_v4()),
        campaign_id,
        panta_context_id,
        assessment_id: adoption.assessment,
        selection: adoption.selection.clone(),
        kind,
        language: "en".into(),
        facts,
        narrative: None,
    }
}

fn selected(root: &Path, review: &Review) -> DraftView {
    let scope = DraftScope::from_material(&review.draft).unwrap();
    take_over(
        root,
        TakeOverInput {
            context: scope.context,
            review: review.operation.clone(),
        },
    )
    .unwrap()
}

fn request(view: &DraftView, order: Vec<FactReference>) -> StageInput {
    StageInput {
        binding: view.binding.clone(),
        request_id: Uuid::new_v4(),
        parent: view.head.operation.clone(),
        order,
        intent: OrderIntent::Reorder,
    }
}

fn settle(root: &Path, save_row: &OrderSave) -> Result<OrderSave, Error> {
    save(root, save_input(save_row))
}

fn save_input(save_row: &OrderSave) -> SaveInput {
    SaveInput {
        binding: save_row.request.binding.clone(),
        request_id: save_row.request.request_id,
        payload_digest: save_row.payload_digest.clone(),
    }
}

fn observe(root: &Path, save_row: &OrderSave, history: Option<HistoryAnchor>) -> OrderCheck {
    check(
        root,
        CheckInput {
            binding: save_row.request.binding.clone(),
            request_id: save_row.request.request_id,
            history,
        },
    )
    .unwrap()
}

fn reopen(root: &Path, view: &DraftView) -> DraftView {
    read_draft(
        root,
        ReadInput {
            context: view.binding.scope.context.clone(),
            draft_id: Some(view.binding.draft_id),
            review: None,
        },
    )
    .unwrap()
    .unwrap()
}

fn export(view: &DraftView) -> ExportInput {
    ExportInput {
        scope: view.binding.scope.clone(),
        draft_id: view.binding.draft_id,
        revision: view.head.operation.clone(),
    }
}

fn material_counts(root: &Path) -> (i64, i64, i64) {
    read(root, |db| db.query_row(
        "SELECT (SELECT count(*) FROM material_reviews),(SELECT count(*) FROM cv_draft_revisions),(SELECT count(*) FROM cv_draft_file_claims)", [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).map_err(|_| Error::StoreUnavailable)).unwrap().unwrap()
}

fn assert_docx_order(root: &Path, revision: &Review, phrases: &[&str]) {
    let stored = super::super::lookup(root, &revision.operation)
        .unwrap()
        .unwrap();
    assert_eq!(stored.digest, revision.content_digest);
    let mut zip = zip::ZipArchive::new(Cursor::new(stored.bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let offsets: Vec<_> = phrases
        .iter()
        .map(|phrase| xml.find(phrase).unwrap())
        .collect();
    assert!(
        offsets.windows(2).all(|pair| pair[0] < pair[1]),
        "unexpected paragraph order"
    );
}

fn reviewed_synthetic_cv(
    root: &Path,
    adoption: &draft_order_fixture::Adoption,
    reviews: &Reviews,
) -> Review {
    reviews
        .review(
            root,
            material(
                adoption,
                Kind::Cv,
                vec![
                    fact(root, "Counted test cartons.\nRecorded the total."),
                    fact(root, "Printed destination labels."),
                    fact(root, "Checked package weights."),
                ],
            ),
        )
        .unwrap()
}

#[test]
fn restore_requires_the_immediate_predecessor_and_gives_equal_bytes_a_new_origin() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::assessment_only(root, goal(root), "42").await;
        let reviews = Reviews::default();
        let original = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let reversed = original.head.order.iter().rev().cloned().collect();
        let changed = stage(root, request(&original, reversed)).unwrap();
        settle(root, &changed).unwrap();
        let second = reopen(root, &original);
        let back = stage(root, request(&second, original.head.order.clone())).unwrap();
        settle(root, &back).unwrap();
        let third = reopen(root, &original);
        let mut wrong = request(&third, original.head.order.clone());
        wrong.intent = OrderIntent::Restore {
            revision: original.head.operation.clone(),
        };
        let refused = stage(root, wrong).unwrap();
        assert_eq!(
            refused.outcome,
            SaveOutcome::Refused {
                reason: Refusal::InvalidRestore
            }
        );
        assert_eq!(settle(root, &refused).unwrap(), refused);
        assert_eq!(reopen(root, &original).head, third.head);
        assert!(
            read_draft(
                root,
                ReadInput {
                    context: second.binding.scope.context.clone(),
                    draft_id: Some(second.binding.draft_id),
                    review: Some(second.review.operation.clone()),
                }
            )
            .unwrap()
            .is_some()
        );
        let historical = reviews.present(root, &second.head.operation).unwrap();
        assert_eq!(historical.operation, second.head.operation);
        assert!(historical.document.is_none());

        let mut correct = request(&third, second.head.order.clone());
        correct.intent = OrderIntent::Restore {
            revision: second.head.operation.clone(),
        };
        let restore = stage(root, correct).unwrap();
        let receipt = settle(root, &restore).unwrap();
        let restored = reopen(root, &original);
        assert!(matches!(receipt.outcome, SaveOutcome::Committed { .. }));
        assert_eq!(restored.head.ordinal, 4);
        assert_ne!(restored.head.operation, second.head.operation);
        assert_eq!(restored.review.content_digest, second.review.content_digest);
        let file = export(&restored);
        present_file(&reviews, root, file.clone()).unwrap();
        let saved = save_file(&reviews, root, file).unwrap();
        let FileOrigin::Generated { review } = saved.origin;
        assert_eq!(review, restored.head.operation);
    });
}

#[test]
fn fresh_takeover_append_unchanged_settlement_and_file_marker_refuse_expiry_at_commit() {
    tauri::async_runtime::block_on(async {
        for source in 0..3 {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = match source {
                0 => draft_order_fixture::current_campaign(root, goal_id, "42").await,
                1 => draft_order_fixture::assessment_only(root, goal_id, "42").await,
                _ => draft_order_fixture::retained_panta(root, goal_id).await,
            };
            let reviews = Reviews::default();
            let original = reviewed_synthetic_cv(root, &adoption, &reviews);
            let expires_at = campaign::with_draft_evidence(
                root,
                adoption.scope,
                adoption.assessment,
                |evidence| Ok(evidence.expires_at),
            )
            .unwrap();
            let takeover = || TakeOverInput {
                context: DraftScope::from_material(&original.draft).unwrap().context,
                review: original.operation.clone(),
            };
            assert!(matches!(
                take_over_at_commit(root, takeover(), || expires_at),
                Err(Error::StaleEvidence)
            ));
            assert!(
                read_draft(
                    root,
                    ReadInput {
                        context: takeover().context,
                        draft_id: None,
                        review: Some(original.operation.clone()),
                    }
                )
                .unwrap()
                .is_none()
            );
            assert!(matches!(
                reviews.present(root, &original.operation).unwrap().state,
                super::super::State::Reviewed
            ));
            let view = take_over_at_commit(root, takeover(), || expires_at - 1).unwrap();
            let recovered = take_over_at_commit(root, takeover(), || {
                panic!("exact takeover replay used a fresh clock")
            })
            .unwrap();
            assert_eq!(view.binding, recovered.binding);
            assert_eq!(view.head, recovered.head);
            let file = export(&view);
            present_file(&reviews, root, file.clone()).unwrap();
            let unchanged = stage(root, request(&view, view.head.order.clone())).unwrap();
            let changed = stage(
                root,
                request(&view, view.head.order.iter().rev().cloned().collect()),
            )
            .unwrap();
            let store = root.join(super::super::FILE);
            let before = fs::read(&store).unwrap();
            for record in [&unchanged, &changed] {
                assert!(matches!(
                    save_at_commit(root, save_input(record), || expires_at),
                    Err(Error::StaleEvidence)
                ));
                assert_eq!(observe(root, record, None).save.unwrap(), *record);
            }
            assert!(matches!(
                save_file_at_commit(&reviews, root, file.clone(), || expires_at),
                Err(Error::StaleEvidence)
            ));
            assert_eq!(before, fs::read(store).unwrap());
            assert!(!root.join("career-documents.sqlite3").exists());
            let no_change =
                save_at_commit(root, save_input(&unchanged), || expires_at - 1).unwrap();
            assert!(matches!(no_change.outcome, SaveOutcome::Unchanged { .. }));
            let receipt = save_at_commit(root, save_input(&changed), || expires_at - 1).unwrap();
            assert!(matches!(receipt.outcome, SaveOutcome::Committed { .. }));
            let expired_clock =
                || -> i64 { panic!("exact terminal replay must precede the clock") };
            assert_eq!(
                save_at_commit(root, save_input(&changed), expired_clock).unwrap(),
                receipt
            );
            assert_eq!(
                save_at_commit(root, save_input(&unchanged), expired_clock).unwrap(),
                no_change
            );
            let file = export(&reopen(root, &view));
            present_file(&reviews, root, file.clone()).unwrap();
            save_file_at_commit(&reviews, root, file.clone(), || expires_at - 1).unwrap();
            save_file_at_commit(&reviews, root, file, expired_clock).unwrap();
        }
    });
}

#[test]
fn clock_crossing_after_materials_binding_rolls_back_takeover_and_each_order_settlement() {
    tauri::async_runtime::block_on(async {
        for action in [
            "expire-bound-takeover",
            "expire-bound-append",
            "expire-bound-unchanged",
        ] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal = goal(root);
            let adoption = draft_order_fixture::current_campaign(root, goal, "42").await;
            let reviews = Reviews::default();
            let original = reviewed_synthetic_cv(root, &adoption, &reviews);
            save_fixture(root, "legacy-operation.json", &original.operation);
            let expires_at = campaign::with_draft_evidence(
                root,
                adoption.scope,
                adoption.assessment,
                |evidence| Ok(evidence.expires_at),
            )
            .unwrap();
            save_fixture(root, "expires-at.json", &expires_at);
            let pending = if action == "expire-bound-takeover" {
                None
            } else {
                let view = selected(root, &original);
                let mut order = view.head.order.clone();
                if action == "expire-bound-append" {
                    order.reverse();
                }
                let pending = stage(root, request(&view, order)).unwrap();
                save_fixture(root, "order-request.json", &pending);
                Some(pending)
            };
            let materials = root.join(super::super::FILE);
            let before = fs::read(&materials).unwrap();
            let writer = PausedChild::start(root, action, "bound-order-commit");
            assert!(
                root.join(format!("{}-journal", super::super::FILE))
                    .is_file()
            );
            save_fixture(root, "synthetic-expiry-crossed.json", &true);
            writer.release();
            assert_eq!(before, fs::read(materials).unwrap());
            if let Some(pending) = pending {
                assert_eq!(observe(root, &pending, None).save.unwrap(), pending);
                assert!(!matches!(
                    settle(root, &pending).unwrap().outcome,
                    SaveOutcome::Pending
                ));
            } else {
                assert_eq!(selected(root, &original).head.ordinal, 1);
            }
            assert!(!root.join("career-documents.sqlite3").exists());
        }
    });
}

#[test]
fn malformed_exact_orders_and_file_claims_are_unavailable() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::assessment_only(root, goal(root), "42").await;
        let reviews = Reviews::default();
        let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let absent = request(&view, view.head.order.clone());
        let make_check = |id| CheckInput {
            binding: view.binding.clone(),
            request_id: id,
            history: None,
        };
        assert!(matches!(
            check(root, make_check(absent.request_id))
                .unwrap()
                .observation,
            Observation::Unobserved
        ));
        let pending = stage(root, request(&view, view.head.order.clone())).unwrap();
        let file = export(&view);
        assert!(check_file(root, file.clone()).unwrap().document.is_none());
        present_file(&reviews, root, file.clone()).unwrap();
        let db_path = root.join(super::super::FILE);
        {
            let db = Connection::open(&db_path).unwrap();
            db.execute(
                "UPDATE cv_order_saves SET payload_digest='short' WHERE request=?",
                [pending.request.request_id.to_string()],
            )
            .unwrap();
            db.execute(
                "INSERT INTO cv_draft_file_claims VALUES(?,'short','short')",
                [file.revision.operation_id.to_string()],
            )
            .unwrap();
        }
        let before = fs::read(&db_path).unwrap();
        assert!(matches!(
            check(root, make_check(pending.request.request_id))
                .unwrap()
                .observation,
            Observation::Unavailable
        ));
        assert!(matches!(
            settle(root, &pending),
            Err(Error::StoreUnavailable)
        ));
        assert!(matches!(
            check_file(root, file.clone()),
            Err(Error::StoreUnavailable)
        ));
        assert!(matches!(
            save_file(&reviews, root, file),
            Err(Error::StoreUnavailable)
        ));
        assert_eq!(before, fs::read(db_path).unwrap());
        assert!(!root.join("career-documents.sqlite3").exists());
    });
}

#[test]
fn native_campaign_order_reopens_multiline_sections_and_restores_fresh_file_custody() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::assessment_only(root, goal_id, "42").await;
        let facts = vec![
            fact(root, "Checked incoming stock.\nRecorded the count."),
            fact(root, "Prepared dispatch labels."),
        ];
        let reviews = Reviews::default();
        let letter = reviews
            .review(root, material(&adoption, Kind::Letter, facts.clone()))
            .unwrap();
        let saved_letter = reviews.save(root, &letter.operation).unwrap();
        let original = reviews
            .review(root, material(&adoption, Kind::Cv, facts.clone()))
            .unwrap();
        let saved_original = reviews.save(root, &original.operation).unwrap();
        let old_bytes = fs::read(root.join(super::super::FILE)).unwrap();
        let passive = read_draft(
            root,
            ReadInput {
                context: DraftScope::from_material(&original.draft).unwrap().context,
                draft_id: None,
                review: None,
            },
        )
        .unwrap();
        assert!(passive.is_none());
        assert_eq!(old_bytes, fs::read(root.join(super::super::FILE)).unwrap());
        let draft = selected(root, &original);
        assert_eq!(draft.head.ordinal, 1);
        assert_eq!(selected(root, &original).binding, draft.binding);
        assert!(file_receipt(root, &export(&draft)).unwrap().is_none());
        let competitor = reviews
            .review(root, material(&adoption, Kind::Cv, facts.clone()))
            .unwrap();
        let context = draft.binding.scope.context.clone();
        assert!(
            take_over(
                root,
                TakeOverInput {
                    context,
                    review: competitor.operation.clone()
                }
            )
            .is_err()
        );

        let mut reversed = draft.head.order.clone();
        reversed.reverse();
        let left = stage(root, request(&draft, reversed.clone())).unwrap();
        let right = stage(root, request(&draft, reversed)).unwrap();
        let before = fs::read(root.join(super::super::FILE)).unwrap();
        let pending = observe(root, &left, None);
        assert!(matches!(
            pending.advisory.unwrap().evidence,
            SourceEligibility::Current
        ));
        assert_eq!(before, fs::read(root.join(super::super::FILE)).unwrap());
        assert_eq!(stage(root, left.request.clone()).unwrap(), left);
        let mut changed_request = left.request.clone();
        changed_request.order.reverse();
        assert!(matches!(
            stage(root, changed_request),
            Err(Error::RequestConflict)
        ));
        let result = settle(root, &left).unwrap();
        let SaveOutcome::Committed { revision } = &result.outcome else {
            panic!("expected a successor");
        };
        assert_eq!(revision.ordinal, 2);
        assert!(matches!(settle(root, &right), Err(Error::StaleParent)));
        let conflicted = observe(root, &right, None).advisory.unwrap();
        assert_eq!(conflicted.head.unwrap().operation, revision.operation);
        assert!(matches!(conflicted.evidence, SourceEligibility::Current));
        let successor = reopen(root, &draft);
        assert_eq!(successor.head, *revision);
        assert_docx_order(
            root,
            &successor.review,
            &[
                "Synthetic warehouse role",
                "Prepared dispatch labels.",
                "Checked incoming stock.",
                "Recorded the count.",
            ],
        );
        let unchanged_counts = material_counts(root);
        let unchanged = stage(root, request(&successor, successor.head.order.clone())).unwrap();
        let unchanged = settle(root, &unchanged).unwrap();
        assert!(matches!(unchanged.outcome, SaveOutcome::Unchanged { .. }));
        assert_eq!(unchanged_counts, material_counts(root));

        let explicit = export(&successor);
        assert!(save_file(&Reviews::default(), root, explicit.clone()).is_err());
        present_file(&reviews, root, explicit.clone()).unwrap();
        let mut restore = request(&successor, draft.head.order.clone());
        restore.intent = OrderIntent::Restore {
            revision: draft.head.operation.clone(),
        };
        let restored = stage(root, restore).unwrap();
        let restored = settle(root, &restored).unwrap();
        assert!(matches!(
            save_file(&reviews, root, explicit),
            Err(Error::StaleParent)
        ));
        let head = reopen(root, &draft);
        assert_eq!(head.head.ordinal, 3);
        assert_ne!(head.head.operation, draft.head.operation);
        assert_eq!(head.review.content_digest, original.content_digest);
        assert_eq!(settle(root, &unchanged).unwrap(), unchanged);
        assert_eq!(settle(root, &left).unwrap(), result);
        assert_eq!(settle(root, &restored).unwrap(), restored);
        let reference = export(&head);
        present_file(&reviews, root, reference.clone()).unwrap();
        let receipt = save_file(&reviews, root, reference.clone()).unwrap();
        assert!(
            matches!(receipt.origin, FileOrigin::Generated {review} if review == head.head.operation)
        );
        let new_file = receipt.document;
        assert_eq!(new_file.content_digest, saved_original.content_digest);
        assert_ne!(new_file.file_version_id, saved_original.file_version_id);
        assert_eq!(
            check_file(root, reference.clone())
                .unwrap()
                .document
                .unwrap()
                .file_version_id,
            new_file.file_version_id
        );
        assert_eq!(
            reviews
                .check(root, &letter.operation)
                .unwrap()
                .unwrap()
                .file_version_id,
            saved_letter.file_version_id
        );
        assert_eq!(
            reviews
                .check(root, &original.operation)
                .unwrap()
                .unwrap()
                .file_version_id,
            saved_original.file_version_id
        );
        let later = stage(root, request(&head, successor.head.order.clone())).unwrap();
        settle(root, &later).unwrap();
        assert_eq!(
            save_file(&Reviews::default(), root, reference)
                .unwrap()
                .document
                .file_version_id,
            new_file.file_version_id
        );
        assert!(!root.join("campaign-document-packets.sqlite3").exists());
    });
}

#[test]
fn both_retained_sources_distinguish_newer_adoption_and_unavailable_before_the_write_callback() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = if panta {
                draft_order_fixture::retained_panta(root, goal_id).await
            } else {
                draft_order_fixture::assessment_only(root, goal_id, "42").await
            };
            let facts = vec![
                fact(root, "Checked the stock."),
                fact(root, "Printed labels."),
            ];
            let reviews = Reviews::default();
            let legacy = reviews
                .review(root, material(&adoption, Kind::Cv, facts))
                .unwrap();
            let view = selected(root, &legacy);
            // The generic presentation preceded membership and must not grant a claim now.
            assert!(reviews.save(root, &legacy.operation).is_err());
            assert!(reviews.check(root, &legacy.operation).unwrap().is_none());
            let file = export(&view);
            present_file(&reviews, root, file.clone()).unwrap();
            let order = view.head.order.iter().rev().cloned().collect();
            let pending = stage(root, request(&view, order)).unwrap();
            let before = fs::read(root.join(super::super::FILE)).unwrap();
            let vacancy = root.join("goal-vacancies.sqlite3");
            let backup = root.join("saved-vacancy-fixture.sqlite3");
            fs::rename(&vacancy, &backup).unwrap();
            let status = observe(root, &pending, None).advisory.unwrap();
            assert!(matches!(status.evidence, SourceEligibility::Unavailable));
            assert_eq!(status.head.unwrap().operation, view.head.operation);
            assert!(matches!(
                settle(root, &pending),
                Err(Error::StoreUnavailable)
            ));
            assert!(matches!(
                save_file(&reviews, root, file.clone()),
                Err(Error::StoreUnavailable)
            ));
            assert!(!vacancy.exists());
            fs::write(&vacancy, b"").unwrap();
            assert!(matches!(
                observe(root, &pending, None).advisory.unwrap().evidence,
                SourceEligibility::Unavailable
            ));
            assert!(fs::read(&vacancy).unwrap().is_empty());
            fs::write(&vacancy, b"unreadable sqlite fixture").unwrap();
            assert!(matches!(
                observe(root, &pending, None).advisory.unwrap().evidence,
                SourceEligibility::Unavailable
            ));
            assert_eq!(fs::read(&vacancy).unwrap(), b"unreadable sqlite fixture");
            fs::remove_file(&vacancy).unwrap();
            fs::rename(&backup, &vacancy).unwrap();
            {
                let mut db = Connection::open(&vacancy).unwrap();
                let tx = db
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .unwrap();
                tx.execute(
                    "UPDATE vacancies SET record=? WHERE goal_id=?",
                    params!["unsettled value", goal_id.to_string()],
                )
                .unwrap();
                let journal = root.join("goal-vacancies.sqlite3-journal");
                let original = fs::read(&journal).unwrap();
                assert!(matches!(
                    observe(root, &pending, None).advisory.unwrap().evidence,
                    SourceEligibility::Unavailable
                ));
                assert_eq!(fs::read(&journal).unwrap(), original);
                tx.rollback().unwrap();
            }
            assert!(matches!(
                observe(root, &pending, None).advisory.unwrap().evidence,
                SourceEligibility::Current
            ));
            let mut observed = campaign::with_draft_evidence(
                root,
                adoption.scope,
                adoption.assessment,
                |evidence| Ok(evidence.observation),
            )
            .unwrap();
            observed.verification_id = Uuid::new_v4();
            observed.observed_at += 1;
            VacancyStore::new(root)
                .adopt_official(&goal_id.to_string(), &observed)
                .unwrap();
            let status = observe(root, &pending, None).advisory.unwrap();
            assert!(matches!(status.evidence, SourceEligibility::StaleEvidence));
            assert!(matches!(settle(root, &pending), Err(Error::StaleEvidence)));
            assert!(matches!(
                save_file(&reviews, root, file),
                Err(Error::StaleEvidence)
            ));
            let history = HistoryAnchor {
                goal_id,
                review: legacy.operation,
            };
            let recovered = observe(root, &pending, Some(history.clone()));
            assert!(recovered.advisory.is_none());
            assert_eq!(recovered.save.unwrap(), pending);
            assert_eq!(before, fs::read(root.join(super::super::FILE)).unwrap());
            assert!(!root.join("career-documents.sqlite3").exists());
        }
    });
}

const CHILD_ROOT: &str = "KAREERO_CAMPAIGN_ORDER_TEST_ROOT";
const CHILD_ACTION: &str = "KAREERO_CAMPAIGN_ORDER_TEST_ACTION";
const CHILD_BARRIER: &str = "KAREERO_CAMPAIGN_ORDER_TEST_BARRIER";
thread_local! {
    static PRESENTING_FILE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn subprocess(root: &Path, action: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "campaign_materials::draft_order::tests::campaign_order_subprocess",
            "--nocapture",
        ])
        .env(CHILD_ROOT, root)
        .env(CHILD_ACTION, action);
    command
}

fn child(root: &Path, action: &str) -> Output {
    subprocess(root, action).output().unwrap()
}

fn wait_for_signal(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !path.is_file() {
        assert!(
            Instant::now() < deadline,
            "barrier did not signal {}",
            path.display()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(crate) fn pause_at(root: &Path, point: &str) {
    if std::env::var_os(CHILD_ROOT).as_deref() != Some(root.as_os_str())
        || std::env::var(CHILD_BARRIER).as_deref() != Ok(point)
        || PRESENTING_FILE.get()
    {
        return;
    }
    fs::write(root.join(format!("{point}.ready")), []).unwrap();
    wait_for_signal(&root.join(format!("{point}.release")));
}

struct PausedChild<'a> {
    process: Child,
    root: &'a Path,
    point: &'a str,
}

impl<'a> PausedChild<'a> {
    fn start(root: &'a Path, action: &str, point: &'a str) -> Self {
        let process = subprocess(root, action)
            .env(CHILD_BARRIER, point)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let paused = Self {
            process,
            root,
            point,
        };
        wait_for_signal(&root.join(format!("{point}.ready")));
        paused
    }

    fn release(mut self) {
        fs::write(self.root.join(format!("{}.release", self.point)), []).unwrap();
        let deadline = Instant::now() + Duration::from_secs(8);
        while self.process.try_wait().unwrap().is_none() {
            assert!(
                Instant::now() < deadline,
                "actor did not finish {}",
                self.point
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut stdout = String::new();
        let mut stderr = String::new();
        self.process
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut stdout)
            .unwrap();
        self.process
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        assert!(self.process.wait().unwrap().success(), "{stdout}\n{stderr}");
    }
}

impl Drop for PausedChild<'_> {
    fn drop(&mut self) {
        if self.process.try_wait().is_ok_and(|status| status.is_none()) {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}

fn save_fixture(root: &Path, name: &str, value: &impl Serialize) {
    fs::write(root.join(name), serde_json::to_vec(value).unwrap()).unwrap();
}

fn load_fixture<T: DeserializeOwned>(root: &Path, name: &str) -> T {
    serde_json::from_slice(&fs::read(root.join(name)).unwrap()).unwrap()
}

#[derive(Serialize, Deserialize)]
struct EarlierPacket {
    receipt: crate::campaign_document_packet::Receipt,
    consent: serde_json::Value,
    documents: Vec<Vec<u8>>,
}

fn read_packet_documents(
    root: &Path,
    receipt: &crate::campaign_document_packet::Receipt,
) -> Vec<Vec<u8>> {
    use crate::career_documents::{DocumentMember, DocumentStore};
    let members: Vec<_> = receipt
        .members()
        .iter()
        .map(|member| DocumentMember {
            file_version_id: member.file_version_id.clone(),
            filename: member.filename.clone(),
            content_digest: member.content_digest.clone(),
        })
        .collect();
    DocumentStore::new(root)
        .read_verified_members(&members)
        .unwrap()
        .into_iter()
        .map(|verified| verified.bytes)
        .collect()
}

fn assert_earlier_packet(root: &Path, earlier: &EarlierPacket) {
    let packet = crate::campaign_document_packet::check(root, &earlier.receipt.operation)
        .unwrap()
        .unwrap();
    assert_eq!(packet, earlier.receipt);
    assert_eq!(read_packet_documents(root, &packet), earlier.documents);
    assert_eq!(
        crate::goal_agent::tests::read_synthetic_campaign_consent(
            root,
            &packet.selection().goal_id
        ),
        earlier.consent
    );
}

#[test]
fn cold_order_and_file_receipts_preserve_an_earlier_packet_and_explicit_consent() {
    use crate::campaign_document_packet::{self as packet, Member, Role};
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
        let Scope::Campaign(campaign_id) = adoption.scope else {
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
                    vec![fact(root, "Checked shipping allocations.")],
                ),
            )
            .unwrap();
        let members: Vec<_> = [(Role::Cv, &cv), (Role::CoverLetter, &letter)]
            .into_iter()
            .map(|(role, review)| {
                let file = reviews.save(root, &review.operation).unwrap();
                Member {
                    role,
                    file_version_id: file.file_version_id,
                    filename: file.filename,
                    content_digest: file.content_digest,
                }
            })
            .collect();
        let packets = packet::Reviews::default();
        let packet = packets
            .review(
                root,
                campaign_id,
                adoption.assessment,
                &adoption.selection,
                &members,
            )
            .unwrap();
        let receipt = packets.save(root, &packet.operation).unwrap();
        let consent = crate::goal_agent::tests::approve_synthetic_campaign_packet(
            root,
            &goal_id.to_string(),
            campaign_id,
            adoption.assessment,
            receipt.operation.clone(),
        );
        let earlier = EarlierPacket {
            documents: read_packet_documents(root, &receipt),
            consent,
            receipt,
        };
        let view = selected(root, &cv);
        let pending = stage(
            root,
            request(&view, view.head.order.iter().rev().cloned().collect()),
        )
        .unwrap();
        assert!(matches!(
            observe(root, &pending, None).advisory.unwrap().evidence,
            SourceEligibility::Current
        ));
        settle(root, &pending).unwrap();
        let successor = reopen(root, &view);
        let file = export(&successor);
        present_file(&reviews, root, file.clone()).unwrap();
        save_file(&reviews, root, file.clone()).unwrap();
        assert_earlier_packet(root, &earlier);
        save_fixture(root, "earlier-packet.json", &earlier);
        save_fixture(root, "file-input.json", &file);
        succeeded(child(root, "read-earlier-packet"));
    });
}

#[test]
fn unsettled_goal_and_malformed_adopted_timing_keep_check_and_writes_unavailable() {
    tauri::async_runtime::block_on(async {
        for source in 0..3 {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = match source {
                0 => draft_order_fixture::current_campaign(root, goal_id, "42").await,
                1 => draft_order_fixture::assessment_only(root, goal_id, "42").await,
                _ => draft_order_fixture::retained_panta(root, goal_id).await,
            };
            let reviews = Reviews::default();
            let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
            let pending = stage(
                root,
                request(&view, view.head.order.iter().rev().cloned().collect()),
            )
            .unwrap();
            let file = export(&view);
            present_file(&reviews, root, file.clone()).unwrap();
            let materials = root.join(super::super::FILE);
            let before = fs::read(&materials).unwrap();
            save_fixture(root, "goal-id.json", &goal_id);
            let writer = PausedChild::start(root, "hold-goal-journal", "goal-journal");
            let journal = root.join("goals.sqlite3-journal");
            let held = fs::read(&journal).unwrap();
            assert!(matches!(
                observe(root, &pending, None).advisory.unwrap().evidence,
                SourceEligibility::Unavailable
            ));
            assert!(matches!(
                settle(root, &pending),
                Err(Error::GoalUnavailable)
            ));
            assert!(matches!(
                save_file(&reviews, root, file.clone()),
                Err(Error::GoalUnavailable)
            ));
            assert_eq!(held, fs::read(&journal).unwrap());
            writer.release();

            let vacancy = root.join("goal-vacancies.sqlite3");
            let db = Connection::open(&vacancy).unwrap();
            let (raw, checked): (String, i64) = db
                .query_row(
                    "SELECT record,checked_ns FROM vacancies WHERE vacancy_id=?",
                    [&adoption.selection.vacancy_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            let mut malformed: serde_json::Value = serde_json::from_str(&raw).unwrap();
            malformed["lastCheckedAt"] = "invalid date".into();
            for (record, ns) in [(malformed.to_string(), checked), (raw.clone(), checked + 1)] {
                db.execute(
                    "UPDATE vacancies SET record=?,checked_ns=? WHERE vacancy_id=?",
                    params![record, ns, adoption.selection.vacancy_id],
                )
                .unwrap();
                let frozen = fs::read(&vacancy).unwrap();
                assert!(matches!(
                    observe(root, &pending, None).advisory.unwrap().evidence,
                    SourceEligibility::Unavailable
                ));
                assert!(matches!(
                    settle(root, &pending),
                    Err(Error::StoreUnavailable)
                ));
                assert!(matches!(
                    save_file(&reviews, root, file.clone()),
                    Err(Error::StoreUnavailable)
                ));
                assert_eq!(frozen, fs::read(&vacancy).unwrap());
            }
            assert_eq!(before, fs::read(materials).unwrap());
            assert!(!root.join("career-documents.sqlite3").exists());
        }
    });
}

#[test]
fn draft_only_supersession_distinguishes_verified_and_malformed_newer_observations() {
    tauri::async_runtime::block_on(async {
        for current in [false, true] {
            for malformed in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path();
                let goal = goal(root);
                let adoption = if current {
                    draft_order_fixture::current_campaign(root, goal, "42").await
                } else {
                    draft_order_fixture::assessment_only(root, goal, "42").await
                };
                let Scope::Campaign(campaign) = adoption.scope else {
                    unreachable!()
                };
                let reviews = Reviews::default();
                let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
                let pending = stage(root, request(&view, view.head.order.clone())).unwrap();
                draft_order_fixture::retain_newer_observation(root, campaign, malformed);
                let advisory = observe(root, &pending, None).advisory.unwrap();
                assert!(matches!(
                    (malformed, advisory.evidence),
                    (true, SourceEligibility::Unavailable)
                        | (false, SourceEligibility::StaleEvidence)
                ));
            }
        }
    });
}

#[test]
fn ordinary_shortlist_keeps_historical_projection_when_draft_proof_cannot_decode_competing_id() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let goal = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal, "42").await;
        let Scope::Campaign(campaign) = adoption.scope else {
            unreachable!()
        };
        let reviews = Reviews::default();
        let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let pending = stage(root, request(&view, view.head.order.clone())).unwrap();
        draft_order_fixture::retain_newer_observation_with_integer_id(root, campaign, goal);
        assert!(matches!(
            observe(root, &pending, None).advisory.unwrap().evidence,
            SourceEligibility::Unavailable
        ));
        assert!(matches!(
            campaign::with_eligible_vacancy(root, campaign, adoption.assessment, |_, _| Ok(())),
            Err(Error::ReviewUnavailable)
        ));
    });
}

#[test]
fn legacy_review_and_present_keep_their_exact_projection_after_takeover() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let goal = goal(root);
        let adoption = draft_order_fixture::current_campaign(root, goal, "42").await;
        let reviews = Reviews::default();
        let original = reviewed_synthetic_cv(root, &adoption, &reviews);
        let operation = &original.operation;
        let request = &original.draft.request;
        let replay = || encode(&reviews.review(root, request.clone()).unwrap()).unwrap();
        let present = || encode(&reviews.present(root, operation).unwrap()).unwrap();
        let (before_replay, before_present) = (replay(), present());
        let draft = selected(root, &original);
        assert_eq!(replay(), before_replay);
        assert_eq!(present(), before_present);
        assert!(!before_replay.contains("draftOwned"));
        assert!(!before_present.contains("draftOwned"));
        let selected = read_draft(
            root,
            ReadInput {
                context: draft.binding.scope.context.clone(),
                draft_id: None,
                review: Some(operation.clone()),
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(selected.binding, draft.binding);
        assert!(matches!(
            reviews.save(root, operation),
            Err(Error::DraftOwnsReview)
        ));
        assert_eq!(material_counts(root), (1, 1, 0));
        assert!(!root.join("career-documents.sqlite3").exists());
    });
}

#[test]
fn unchanged_verification_id_with_conflicting_custody_is_unavailable_for_all_draft_sources() {
    tauri::async_runtime::block_on(async {
        for source in 0..3 {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = match source {
                0 => draft_order_fixture::current_campaign(root, goal_id, "42").await,
                1 => draft_order_fixture::assessment_only(root, goal_id, "42").await,
                _ => draft_order_fixture::retained_panta(root, goal_id).await,
            };
            let reviews = Reviews::default();
            let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
            let pending = stage(
                root,
                request(&view, view.head.order.iter().rev().cloned().collect()),
            )
            .unwrap();
            let file = export(&view);
            present_file(&reviews, root, file.clone()).unwrap();
            let vacancy = root.join("goal-vacancies.sqlite3");
            let db = Connection::open(&vacancy).unwrap();
            assert_eq!(db.execute(
                "UPDATE vacancies SET record=json_set(record,'$.officialSource.contentSha256',?) WHERE vacancy_id=?",
                params!["c".repeat(64), adoption.selection.vacancy_id],
            ).unwrap(), 1);
            drop(db);
            let materials = root.join(super::super::FILE);
            let before = fs::read(&materials).unwrap();
            let adopted = fs::read(&vacancy).unwrap();
            let check = observe(root, &pending, None);
            assert_eq!(check.save.unwrap(), pending);
            assert!(matches!(
                check.advisory.unwrap().evidence,
                SourceEligibility::Unavailable
            ));
            assert!(matches!(
                settle(root, &pending),
                Err(Error::StoreUnavailable)
            ));
            assert!(matches!(
                save_file(&reviews, root, file),
                Err(Error::StoreUnavailable)
            ));
            assert_eq!(before, fs::read(materials).unwrap());
            assert_eq!(adopted, fs::read(vacancy).unwrap());
            assert!(!root.join("career-documents.sqlite3").exists());
        }
    });
}

#[test]
fn fresh_nondraft_panta_review_and_file_claim_hold_after_publication_changes() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::retained_panta(root, goal_id).await;
        let Scope::Panta { context, .. } = adoption.scope else {
            panic!("expected retained Panta context");
        };
        let reviews = Reviews::default();
        let original = reviewed_synthetic_cv(root, &adoption, &reviews);
        reviews.present(root, &original.operation).unwrap();
        let original_file = reviews.save(root, &original.operation).unwrap();
        let mut pending = original.draft.request.clone();
        pending.operation_id = Some(Uuid::new_v4());
        let pending = reviews.review(root, pending).unwrap();
        reviews.present(root, &pending.operation).unwrap();
        let mut fresh = original.draft.request.clone();
        let fresh_id = Uuid::new_v4();
        fresh.operation_id = Some(fresh_id);
        let newer = draft_order_fixture::prepare_panta_verification(root, goal_id, context).await;
        let result = draft_order_fixture::persist_panta_verification(root, &newer, &"b".repeat(64))
            .await
            .unwrap();
        assert_eq!(result["status"], "verified");
        let bytes = || {
            [
                super::super::FILE,
                "career-documents.sqlite3",
                "goal-vacancies.sqlite3",
            ]
            .map(|name| fs::read(root.join(name)).unwrap())
        };
        let before = bytes();
        let fresh_presenter = Reviews::default();
        assert!(matches!(
            fresh_presenter.present(root, &pending.operation),
            Err(Error::StaleRevision)
        ));
        assert!(fresh_presenter.presented.lock().unwrap().is_empty());
        assert!(matches!(
            reviews.review(root, fresh),
            Err(Error::StaleRevision)
        ));
        assert!(matches!(
            reviews.save(root, &pending.operation),
            Err(Error::StaleRevision)
        ));
        assert!(
            super::super::recorded_review(root, goal_id, fresh_id)
                .unwrap()
                .is_none()
        );
        assert!(reviews.check(root, &pending.operation).unwrap().is_none());
        let historical = fresh_presenter.present(root, &original.operation).unwrap();
        assert!(matches!(historical.state, super::super::State::Saved));
        assert_eq!(
            encode(&historical.document.unwrap()).unwrap(),
            encode(&original_file).unwrap()
        );
        assert_eq!(
            encode(&reviews.save(root, &original.operation).unwrap()).unwrap(),
            encode(&original_file).unwrap()
        );
        assert_eq!(before, bytes());
    });
}

#[test]
fn panta_material_review_and_legacy_claim_commit_require_live_authority() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::retained_panta(root, goal_id).await;
        let reviews = Reviews::default();
        let original = reviewed_synthetic_cv(root, &adoption, &reviews);
        let previous_file = reviews.save(root, &original.operation).unwrap();
        let expires_at =
            campaign::with_draft_evidence(root, adoption.scope, adoption.assessment, |evidence| {
                Ok(evidence.expires_at)
            })
            .unwrap();
        let mut next = original.draft.request.clone();
        let next_id = Uuid::new_v4();
        next.operation_id = Some(next_id);
        let materials = root.join(super::super::FILE);
        let read_lock = || {
            let db = Connection::open(&materials).unwrap();
            db.execute_batch("BEGIN; SELECT COUNT(*) FROM material_reviews;")
                .unwrap();
            db
        };

        let reader = read_lock();
        assert!(matches!(
            reviews.review_at_commit(root, next.clone(), || expires_at - 1),
            Err(Error::StoreUnavailable)
        ));
        reader.execute_batch("ROLLBACK").unwrap();
        assert!(matches!(
            reviews.review_at_commit(root, next.clone(), || expires_at),
            Err(Error::StaleRevision)
        ));
        assert!(
            super::super::recorded_review(root, goal_id, next_id)
                .unwrap()
                .is_none()
        );

        let next = reviews
            .review_at_commit(root, next, || expires_at - 1)
            .unwrap();
        let reader = read_lock();
        assert!(matches!(
            reviews.save_at_commit(root, &next.operation, || expires_at - 1),
            Err(Error::StoreUnavailable)
        ));
        reader.execute_batch("ROLLBACK").unwrap();
        assert!(matches!(
            reviews.save_at_commit(root, &next.operation, || expires_at),
            Err(Error::StaleRevision)
        ));
        let stored = super::super::lookup(root, &next.operation)
            .unwrap()
            .unwrap();
        assert!(!stored.save_attempted);
        assert!(reviews.check(root, &next.operation).unwrap().is_none());
        assert!(matches!(
            reviews.present(root, &next.operation).unwrap().state,
            super::super::State::Reviewed
        ));
        assert_eq!(
            encode(&reviews.check(root, &original.operation).unwrap().unwrap()).unwrap(),
            encode(&previous_file).unwrap()
        );
        reviews
            .save_at_commit(root, &next.operation, || expires_at - 1)
            .unwrap();
    });
}

#[test]
fn retained_panta_refuses_missing_or_unsupported_adoption_versions() {
    tauri::async_runtime::block_on(async {
        for version in [None, Some(2)] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = draft_order_fixture::retained_panta(root, goal_id).await;
            let connection = rusqlite::Connection::open(root.join("campaigns.sqlite3")).unwrap();
            let adoption_id: String = connection.query_row(
                "SELECT id FROM requests WHERE json_extract(receipt,'$.kind')='panta_local_adoption'",
                [],
                |row| row.get(0),
            ).unwrap();
            drop(connection);
            draft_order_fixture::edit_panta_request(root, &json!(adoption_id), |receipt| {
                if let Some(version) = version {
                    receipt["version"] = json!(version);
                } else {
                    receipt.as_object_mut().unwrap().remove("version");
                }
            });
            let input = material(
                &adoption,
                Kind::Cv,
                vec![fact(root, "Counted test cartons.")],
            );
            assert!(matches!(
                Reviews::default().review(root, input),
                Err(Error::ReviewUnavailable)
            ));
            assert!(!root.join(super::super::FILE).exists());
        }
    });
}

#[test]
fn newer_panta_publication_fences_append_and_file_marker_without_changing_adoption() {
    tauri::async_runtime::block_on(async {
        for file in [false, true] {
            for publication_first in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path();
                let goal = goal(root);
                let adoption = draft_order_fixture::retained_panta(root, goal).await;
                let Scope::Panta { context, .. } = adoption.scope else {
                    unreachable!()
                };
                let reviews = Reviews::default();
                let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
                let pending = stage(
                    root,
                    request(&view, view.head.order.iter().rev().cloned().collect()),
                )
                .unwrap();
                let input = export(&view);
                present_file(&reviews, root, input.clone()).unwrap();
                save_fixture(root, "order-request.json", &pending);
                save_fixture(root, "file-input.json", &input);
                let next =
                    draft_order_fixture::prepare_panta_verification(root, goal, context).await;
                save_fixture(root, "panta-publication.json", &next);
                let vacancy = root.join("goal-vacancies.sqlite3");
                let adopted = fs::read(&vacancy).unwrap();
                let materials = root.join(super::super::FILE);
                let before = fs::read(&materials).unwrap();

                if publication_first {
                    let action = if file {
                        "stale-draft-file"
                    } else {
                        "stale-order"
                    };
                    let editor = PausedChild::start(root, action, "before-draft-campaign-read");
                    succeeded(child(root, "persist-panta-publication"));
                    editor.release();
                    assert_eq!(before, fs::read(&materials).unwrap());
                    assert!(matches!(
                        observe(root, &pending, None).advisory.unwrap().evidence,
                        SourceEligibility::StaleEvidence
                    ));
                    assert!(!root.join("career-documents.sqlite3").exists());

                    draft_order_fixture::malform_panta_verification(root, &next["requestId"]);
                    assert!(matches!(
                        observe(root, &pending, None).advisory.unwrap().evidence,
                        SourceEligibility::Unavailable
                    ));
                    assert!(matches!(
                        settle(root, &pending),
                        Err(Error::StoreUnavailable)
                    ));
                    assert!(matches!(
                        save_file(&reviews, root, input),
                        Err(Error::StoreUnavailable)
                    ));
                    assert_eq!(before, fs::read(&materials).unwrap());
                } else {
                    let writer = PausedChild::start(
                        root,
                        "held-panta-publication",
                        "panta-publication-admitted",
                    );
                    let action = if file { "save-draft-file" } else { "settle" };
                    let editor = PausedChild::start(root, action, "held-adopted-read");
                    writer.release();
                    editor.release();
                    let replay = draft_order_fixture::persist_panta_verification(
                        root,
                        &next,
                        &"b".repeat(64),
                    )
                    .await
                    .unwrap();
                    assert_eq!(replay["status"], "pending");
                    let next =
                        draft_order_fixture::prepare_panta_verification(root, goal, context).await;
                    let verified = draft_order_fixture::persist_panta_verification(
                        root,
                        &next,
                        &"c".repeat(64),
                    )
                    .await
                    .unwrap();
                    assert_eq!(verified["status"], "verified");
                    let frozen = fs::read(&materials).unwrap();
                    if file {
                        let winner = check_file(root, input.clone()).unwrap().document.unwrap();
                        assert_eq!(
                            encode(&save_file(&reviews, root, input).unwrap().document).unwrap(),
                            encode(&winner).unwrap()
                        );
                    } else {
                        let winner = observe(root, &pending, None);
                        assert!(winner.advisory.is_none());
                        let receipt = winner.save.unwrap();
                        assert!(matches!(receipt.outcome, SaveOutcome::Committed { .. }));
                        assert_eq!(settle(root, &pending).unwrap(), receipt);
                    }
                    assert_eq!(frozen, fs::read(&materials).unwrap());
                }
                assert_eq!(adopted, fs::read(vacancy).unwrap());
            }
        }
    });
}

fn assert_unavailable_competitor_at_every_write(
    root: &Path,
    reviews: &Reviews,
    pending: &[OrderSave],
    input: ExportInput,
) {
    let files = [
        "campaigns.sqlite3",
        "goal-vacancies.sqlite3",
        super::super::FILE,
    ];
    let snapshot = || files.map(|name| fs::read(root.join(name)).unwrap());
    let before = snapshot();
    let counts = material_counts(root);
    let custody = fs::read(root.join("career-documents.sqlite3")).ok();
    for row in pending {
        let read = observe(root, row, None);
        assert!(matches!(
            read.advisory.unwrap().evidence,
            SourceEligibility::Unavailable
        ));
        assert_eq!(read.save.unwrap(), *row);
        assert!(matches!(settle(root, row), Err(Error::StoreUnavailable)));
    }
    assert!(matches!(
        save_file(reviews, root, input),
        Err(Error::StoreUnavailable)
    ));
    assert_eq!(snapshot(), before);
    assert_eq!(material_counts(root), counts);
    assert_eq!(
        fs::read(root.join("career-documents.sqlite3")).ok(),
        custody
    );
}

fn replace_with_conflicting_projected_text(observation: &mut serde_json::Value) {
    use sha2::{Digest, Sha256};

    let text = "This differs from the original projection but has a valid text digest.";
    observation["text"] = text.into();
    observation["textSha256"] = format!("{:x}", Sha256::digest(text)).into();
    observation["headingSpans"] = serde_json::json!([]);
}

#[test]
fn campaign_draft_rejects_missing_unknown_or_other_lead_approval_on_the_same_native_candidate() {
    tauri::async_runtime::block_on(async {
        for case in [
            "missing approval",
            "unknown approval",
            "real approval for the other lead",
            "copied foreign producer stamp",
        ] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
            let reviews = Reviews::default();
            let initial = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
            let historical = export(&initial);
            present_file(&reviews, root, historical.clone()).unwrap();
            save_file(&reviews, root, historical.clone()).unwrap();
            let original_file = encode(&check_file(root, historical.clone()).unwrap()).unwrap();

            let advance = stage(
                root,
                request(&initial, initial.head.order.iter().rev().cloned().collect()),
            )
            .unwrap();
            settle(root, &advance).unwrap();
            let current = reopen(root, &initial);
            let pending = [
                stage(root, request(&current, current.head.order.clone())).unwrap(),
                stage(
                    root,
                    request(&current, current.head.order.iter().rev().cloned().collect()),
                )
                .unwrap(),
            ];
            let output = export(&current);
            present_file(&reviews, root, output.clone()).unwrap();
            draft_order_fixture::retain_campaign_competitor_pair(
                root,
                goal_id,
                current.binding.scope.publication.observed_at,
                case == "copied foreign producer stamp",
                |same, foreign| match case {
                    "missing approval" => {
                        same.as_object_mut().unwrap().remove("approval");
                    }
                    "unknown approval" => same["approval"] = "9".repeat(64).into(),
                    "real approval for the other lead" | "copied foreign producer stamp" => {
                        same["approval"] = foreign["approval"].clone()
                    }
                    _ => unreachable!(),
                },
            )
            .await;
            eprintln!("checking exact candidate admission with {case}");
            assert!(check_file(root, output.clone()).unwrap().document.is_none());
            assert_unavailable_competitor_at_every_write(root, &reviews, &pending, output);
            assert_eq!(
                encode(&check_file(root, historical).unwrap()).unwrap(),
                original_file
            );
        }
    });
}

#[test]
fn matching_campaign_candidates_with_missing_or_conflicting_projections_hold_draft_writes() {
    tauri::async_runtime::block_on(async {
        for case in [
            "equal-time-conflicting-content",
            "equal-time-conflicting-projected-text",
            "status-and-digest-missing",
            "pending-status-and-damaged-digest",
            "pending-status-with-posting-custody",
            "missing-id",
            "missing-status",
            "pending-status-with-completed-observation",
            "equal-time-missing-id",
            "equal-time-conflicting-posting",
            "missing-mirror-time",
            "wrong-mirror-time-type",
            "same-time-missing-mirror-digest",
            "changed-mirror-posting",
            "changed-embedded-posting",
            "both-posting-projections-missing",
            "pending-with-scalar-observation",
            "missing-status-with-array-posting",
            "mirrored-url-targets-different-posting",
            "missing-source-and-both-posting-identities",
            "missing-state-and-all-publication-output",
            "unknown-state-and-all-publication-output",
            "completed-observation-in-claimed-attempt",
            "completed-observation-in-unavailable-attempt",
            "same-id-from-another-attempt",
            "mixed-valid-and-malformed",
        ] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal_id = goal(root);
            let adoption = draft_order_fixture::current_campaign(root, goal_id, "42").await;
            let Scope::Campaign(campaign) = adoption.scope else {
                unreachable!()
            };
            let reviews = Reviews::default();
            let initial = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
            let historical = export(&initial);
            present_file(&reviews, root, historical.clone()).unwrap();
            save_file(&reviews, root, historical.clone()).unwrap();
            let original_file = encode(&check_file(root, historical.clone()).unwrap()).unwrap();
            let advance = stage(
                root,
                request(&initial, initial.head.order.iter().rev().cloned().collect()),
            )
            .unwrap();
            settle(root, &advance).unwrap();
            let view = reopen(root, &initial);
            let closed = stage(root, request(&view, view.head.order.clone())).unwrap();
            let settled = settle(root, &closed).unwrap();
            let pending = [
                stage(root, request(&view, view.head.order.clone())).unwrap(),
                stage(
                    root,
                    request(&view, view.head.order.iter().rev().cloned().collect()),
                )
                .unwrap(),
            ];
            let input = export(&view);
            present_file(&reviews, root, input.clone()).unwrap();
            draft_order_fixture::retain_newer_observation(root, campaign, false);
            if case == "completed-observation-in-claimed-attempt" {
                draft_order_fixture::set_newest_campaign_attempt_status(root, campaign, "claimed");
            } else if case == "completed-observation-in-unavailable-attempt" {
                draft_order_fixture::set_newest_campaign_attempt_status(
                    root,
                    campaign,
                    "unavailable",
                );
            } else if case == "mixed-valid-and-malformed" {
                draft_order_fixture::retain_newer_observation(root, campaign, false);
                draft_order_fixture::edit_newest_campaign_publication(root, campaign, |row| {
                    let time = row["observation"]["observedAt"].as_i64().unwrap() - 3;
                    row["observation"]["observedAt"] = time.into();
                    row["posting"].as_object_mut().unwrap().remove("observedAt");
                });
            } else {
                draft_order_fixture::edit_newest_campaign_publication(root, campaign, |row| {
                    if case.starts_with("equal-time-") {
                        let time = view.binding.scope.publication.observed_at;
                        row["posting"]["observedAt"] = time.into();
                        row["observation"]["observedAt"] = time.into();
                    }
                    match case {
                        "equal-time-conflicting-content" => {
                            let digest = "e".repeat(64);
                            row["posting"]["contentSha256"] = digest.clone().into();
                            row["observation"]["contentSha256"] = digest.into();
                        }
                        "equal-time-conflicting-projected-text" => {
                            replace_with_conflicting_projected_text(&mut row["observation"]);
                        }
                        "status-and-digest-missing" => {
                            row.as_object_mut().unwrap().remove("state");
                            row["observation"]
                                .as_object_mut()
                                .unwrap()
                                .remove("responseSha256");
                        }
                        "pending-status-and-damaged-digest" => {
                            row["state"] = "pending".into();
                            row["observation"]["responseSha256"] = "damaged".into();
                        }
                        "pending-status-with-posting-custody" => {
                            row["state"] = "pending".into();
                            row["observation"] = serde_json::Value::Null;
                        }
                        "missing-id" | "equal-time-missing-id" => {
                            row.as_object_mut().unwrap().remove("id");
                        }
                        "missing-status" => {
                            row.as_object_mut().unwrap().remove("state");
                        }
                        "pending-status-with-completed-observation" => {
                            row["state"] = "pending".into()
                        }
                        "missing-mirror-time" => {
                            row["posting"].as_object_mut().unwrap().remove("observedAt");
                        }
                        "wrong-mirror-time-type" => row["posting"]["observedAt"] = "invalid".into(),
                        "same-time-missing-mirror-digest" => {
                            let old = row["observation"]["observedAt"].as_i64().unwrap() - 1;
                            row["observation"]["observedAt"] = old.into();
                            row["posting"]["observedAt"] = old.into();
                            row["observation"]["responseSha256"] = "c".repeat(64).into();
                            row["posting"]
                                .as_object_mut()
                                .unwrap()
                                .remove("responseSha256");
                        }
                        "changed-mirror-posting" | "equal-time-conflicting-posting" => {
                            row["posting"]["postingId"] = "43".into()
                        }
                        "changed-embedded-posting" => {
                            row["observation"]["identity"]["postingId"] = "43".into()
                        }
                        "both-posting-projections-missing" => {
                            row.as_object_mut().unwrap().remove("posting");
                            row.as_object_mut().unwrap().remove("observation");
                        }
                        "pending-with-scalar-observation" => {
                            row["state"] = "pending".into();
                            row["posting"] = serde_json::Value::Null;
                            row["observation"] = 42.into();
                        }
                        "missing-status-with-array-posting" => {
                            row.as_object_mut().unwrap().remove("state");
                            row["posting"] = serde_json::json!([]);
                            row["observation"] = serde_json::Value::Null;
                        }
                        "mirrored-url-targets-different-posting" => {
                            let wrong =
                                "https://boards-api.greenhouse.io/v1/boards/synthetic/jobs/43";
                            row["posting"]["apiUrl"] = wrong.into();
                            row["observation"]["apiUrl"] = wrong.into();
                        }
                        "missing-state-and-all-publication-output"
                        | "unknown-state-and-all-publication-output" => {
                            let fields = row.as_object_mut().unwrap();
                            for key in ["state", "posting", "observation"] {
                                fields.remove(key);
                            }
                            if case.starts_with("unknown-") {
                                row["state"] = "unrecognized".into();
                            }
                        }
                        "missing-source-and-both-posting-identities" => {
                            row.as_object_mut().unwrap().remove("sourceUrl");
                            row.as_object_mut().unwrap().remove("posting");
                            row["observation"]
                                .as_object_mut()
                                .unwrap()
                                .remove("identity");
                        }
                        "same-id-from-another-attempt" => {
                            let id = view.binding.scope.publication.verification_id.to_string();
                            row["id"] = id.clone().into();
                            row["observation"]["verificationId"] = id.into();
                        }
                        _ => unreachable!(),
                    }
                });
            }
            eprintln!("checking campaign publication variant {case}");
            assert_eq!(
                encode(&check_file(root, input.clone()).unwrap().document).unwrap(),
                "null"
            );
            assert_unavailable_competitor_at_every_write(root, &reviews, &pending, input);
            assert_eq!(
                encode(&check_file(root, historical).unwrap()).unwrap(),
                original_file
            );
            assert_eq!(observe(root, &closed, None).save.unwrap(), settled);
            assert_eq!(settle(root, &closed).unwrap(), settled);
        }
    });
}

#[test]
fn matching_panta_candidates_require_consistent_posting_recency_and_frozen_intake_scope() {
    tauri::async_runtime::block_on(async {
        for case in [
            "missing-kind-with-frozen-intake",
            "missing-kind-and-receipt-identities",
            "both-posting-projections-missing",
            "pending-with-scalar-observation",
            "missing-status-with-array-observation",
            "equal-time-conflicting-content",
            "equal-time-conflicting-projected-text",
            "status-and-digest-missing",
            "pending-status-and-damaged-digest",
            "mirrored-posting",
            "missing-status",
            "pending-status-with-completed-observation",
            "equal-time-conflicting-posting",
            "equal-time-missing-intake-operation",
            "scope-missing",
            "context-missing",
            "context-invalid",
            "context-mirrored-foreign",
            "bad-official-operation",
            "missing-intake-pointer-and-both-posting-identities",
            "real-foreign-intake-pointer-and-both-posting-identities",
            "pending-with-application-url",
            "pending-with-generic-summary",
            "pending-with-generic-channels",
            "missing-status-and-all-publication-output",
            "unknown-status-and-all-publication-output",
            "missing-time",
            "missing-digest",
        ] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal = goal(root);
            let adoption = draft_order_fixture::retained_panta(root, goal).await;
            let Scope::Panta { context, .. } = adoption.scope else {
                unreachable!()
            };
            let reviews = Reviews::default();
            let initial = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
            let historical = export(&initial);
            present_file(&reviews, root, historical.clone()).unwrap();
            save_file(&reviews, root, historical.clone()).unwrap();
            let original_file = encode(&check_file(root, historical.clone()).unwrap()).unwrap();
            let advance = stage(
                root,
                request(&initial, initial.head.order.iter().rev().cloned().collect()),
            )
            .unwrap();
            settle(root, &advance).unwrap();
            let view = reopen(root, &initial);
            let closed = stage(root, request(&view, view.head.order.clone())).unwrap();
            let settled = settle(root, &closed).unwrap();
            let pending = [
                stage(root, request(&view, view.head.order.clone())).unwrap(),
                stage(
                    root,
                    request(&view, view.head.order.iter().rev().cloned().collect()),
                )
                .unwrap(),
            ];
            let input = export(&view);
            present_file(&reviews, root, input.clone()).unwrap();
            let next = draft_order_fixture::prepare_panta_verification(root, goal, context).await;
            let digest = if case.starts_with("equal-time-") {
                view.binding.scope.publication.response_sha256.clone()
            } else {
                "b".repeat(64)
            };
            let read = draft_order_fixture::persist_panta_verification(root, &next, &digest)
                .await
                .unwrap();
            assert_eq!(read["status"], "verified");
            let id = if case.starts_with("scope-") || case.starts_with("context-") {
                &next["operationId"]
            } else {
                &next["requestId"]
            };
            let foreign_intake = if case
                == "real-foreign-intake-pointer-and-both-posting-identities"
            {
                let other =
                    draft_order_fixture::new_panta_context(root, goal, campaign::now() + 600).await;
                Some(
                    draft_order_fixture::prepare_panta_verification_for_posting(
                        root,
                        goal,
                        other,
                        "https://jobs.lever.co/fixture/d3eb4326-2a5a-45b0-962c-beef75d56f45",
                    )
                    .await["operationId"]
                        .clone(),
                )
            } else {
                None
            };
            draft_order_fixture::edit_panta_request(root, id, |row| {
                if case.starts_with("equal-time-") {
                    row["observation"]["observedAt"] =
                        view.binding.scope.publication.observed_at.into();
                }
                match case {
                    "missing-kind-with-frozen-intake" => {
                        row.as_object_mut().unwrap().remove("kind");
                    }
                    "missing-kind-and-receipt-identities" => {
                        row.as_object_mut().unwrap().remove("kind");
                        row.as_object_mut().unwrap().remove("verificationId");
                        row["observation"]
                            .as_object_mut()
                            .unwrap()
                            .remove("verificationId");
                    }
                    "both-posting-projections-missing"
                    | "missing-intake-pointer-and-both-posting-identities"
                    | "real-foreign-intake-pointer-and-both-posting-identities" => {
                        if case == "missing-intake-pointer-and-both-posting-identities" {
                            row.as_object_mut().unwrap().remove("operationId");
                        }
                        if let Some(foreign_intake) = foreign_intake {
                            row["operationId"] = foreign_intake;
                        }
                        for key in ["authority", "tenant", "postingId"] {
                            row.as_object_mut().unwrap().remove(key);
                        }
                        row["observation"]
                            .as_object_mut()
                            .unwrap()
                            .remove("identity");
                    }
                    "pending-with-scalar-observation" => {
                        row["status"] = "pending".into();
                        row["observation"] = 42.into();
                    }
                    "missing-status-with-array-observation" => {
                        row.as_object_mut().unwrap().remove("status");
                        row["observation"] = serde_json::json!([]);
                    }
                    "equal-time-conflicting-content" => {
                        row["observation"]["contentSha256"] = "e".repeat(64).into();
                    }
                    "equal-time-conflicting-projected-text" => {
                        replace_with_conflicting_projected_text(&mut row["observation"]);
                    }
                    "status-and-digest-missing" => {
                        row.as_object_mut().unwrap().remove("status");
                        row["observation"]
                            .as_object_mut()
                            .unwrap()
                            .remove("responseSha256");
                    }
                    "pending-status-and-damaged-digest" => {
                        row["status"] = "pending".into();
                        row["observation"]["responseSha256"] = "damaged".into();
                    }
                    "mirrored-posting" | "equal-time-conflicting-posting" => {
                        row["postingId"] = "not-the-embedded-posting".into()
                    }
                    "missing-status" => {
                        row.as_object_mut().unwrap().remove("status");
                    }
                    "pending-status-with-completed-observation" => row["status"] = "pending".into(),
                    "equal-time-missing-intake-operation" => {
                        row.as_object_mut().unwrap().remove("operationId");
                    }
                    "scope-missing" => {
                        row.as_object_mut().unwrap().remove("scope");
                    }
                    "context-missing" => {
                        row["scope"].as_object_mut().unwrap().remove("contextId");
                    }
                    "context-invalid" => row["scope"]["contextId"] = 42.into(),
                    "context-mirrored-foreign" => {
                        row["scope"]["contextId"] = Uuid::new_v4().to_string().into()
                    }
                    "pending-with-application-url"
                    | "pending-with-generic-summary"
                    | "pending-with-generic-channels" => {
                        row["status"] = "pending".into();
                        row["observation"] = serde_json::Value::Null;
                        match case {
                            "pending-with-application-url" => {
                                row["applicationUrl"] =
                                    "https://jobs.lever.co/synthetic/apply".into()
                            }
                            "pending-with-generic-summary" => {
                                row["genericSummary"] = serde_json::json!({})
                            }
                            "pending-with-generic-channels" => {
                                row["genericChannels"] = serde_json::json!([])
                            }
                            _ => unreachable!(),
                        }
                    }
                    "missing-status-and-all-publication-output"
                    | "unknown-status-and-all-publication-output" => {
                        let fields = row.as_object_mut().unwrap();
                        for key in [
                            "status",
                            "observation",
                            "applicationUrl",
                            "genericSummary",
                            "genericChannels",
                        ] {
                            fields.remove(key);
                        }
                        if case.starts_with("unknown-") {
                            row["status"] = "unrecognized".into();
                        }
                    }
                    "bad-official-operation" => row["operationId"] = 42.into(),
                    "missing-time" => {
                        row["observation"]
                            .as_object_mut()
                            .unwrap()
                            .remove("observedAt");
                    }
                    "missing-digest" => {
                        row["observation"]
                            .as_object_mut()
                            .unwrap()
                            .remove("responseSha256");
                    }
                    _ => unreachable!(),
                }
            });
            eprintln!("checking Panta publication variant {case}");
            assert_eq!(
                encode(&check_file(root, input.clone()).unwrap().document).unwrap(),
                "null"
            );
            assert_unavailable_competitor_at_every_write(root, &reviews, &pending, input);
            assert_eq!(
                encode(&check_file(root, historical).unwrap()).unwrap(),
                original_file
            );
            assert_eq!(observe(root, &closed, None).save.unwrap(), settled);
            assert_eq!(settle(root, &closed).unwrap(), settled);
        }
    });
}

#[test]
fn equivalent_verified_and_unfinished_publications_leave_draft_current() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let goal = goal(root);
            let content = "<h2>Requirements</h2><p>No requirements.</p><h2>How to apply</h2><p>To apply, send your CV to hiring@example.invalid.</p>";
            let adoption = if panta {
                draft_order_fixture::retained_panta_with_content(root, goal, content).await
            } else {
                draft_order_fixture::current_campaign(root, goal, "42").await
            };
            let reviews = Reviews::default();
            let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
            let unchanged = stage(root, request(&view, view.head.order.clone())).unwrap();
            let changed = stage(
                root,
                request(&view, view.head.order.iter().rev().cloned().collect()),
            )
            .unwrap();
            let input = export(&view);
            present_file(&reviews, root, input.clone()).unwrap();

            let publication = &view.binding.scope.publication;
            match adoption.scope {
                Scope::Campaign(campaign) => {
                    draft_order_fixture::retain_newer_observation(root, campaign, false);
                    draft_order_fixture::edit_newest_campaign_publication(root, campaign, |row| {
                        row["posting"]["observedAt"] = publication.observed_at.into();
                        row["observation"]["observedAt"] = publication.observed_at.into();
                        let layout = &mut row["observation"]["applicationEmail"]["cvLayout"];
                        assert_eq!(layout["kind"], "active_plain");
                        layout["kind"] = "plain".into();
                    });
                    draft_order_fixture::alias_newest_campaign_publication(root, campaign);
                    draft_order_fixture::leave_campaign_verification_pending(root, goal, "42")
                        .await;
                }
                Scope::Panta { context, .. } => {
                    let next =
                        draft_order_fixture::prepare_panta_verification(root, goal, context).await;
                    let saved = draft_order_fixture::persist_panta_verification_with_content(
                        root,
                        &next,
                        &publication.response_sha256,
                        content,
                    )
                    .await
                    .unwrap();
                    assert_eq!(saved["status"], "verified");
                    draft_order_fixture::edit_panta_request(root, &next["requestId"], |row| {
                        row["observation"]["observedAt"] = publication.observed_at.into();
                        let layout = &mut row["observation"]["applicationEmail"]["cvLayout"];
                        assert_eq!(layout["kind"], "active_plain");
                        layout["kind"] = "plain".into();
                    });
                    let reserved =
                        draft_order_fixture::prepare_panta_verification(root, goal, context).await;
                    draft_order_fixture::leave_panta_verification_pending(root, &reserved).await;
                }
            }
            for pending in [&unchanged, &changed] {
                let checked = observe(root, pending, None);
                assert!(matches!(
                    checked.advisory.unwrap().evidence,
                    SourceEligibility::Current
                ));
                assert_eq!(checked.save.unwrap(), *pending);
            }
            assert!(matches!(
                settle(root, &unchanged).unwrap().outcome,
                SaveOutcome::Unchanged { .. }
            ));
            save_file(&reviews, root, input).unwrap();
            assert!(matches!(
                settle(root, &changed).unwrap().outcome,
                SaveOutcome::Committed { .. }
            ));
        }
    });
}

#[test]
fn foreign_campaign_producer_overrides_damaged_current_posting_mirror() {
    tauri::async_runtime::block_on(assert_damaged_foreign_publication_is_disjoint(
        "campaign posting",
    ));
}

#[test]
fn foreign_panta_producer_overrides_damaged_current_context_or_goal_mirror() {
    tauri::async_runtime::block_on(async {
        for case in ["Panta context", "Panta goal"] {
            assert_damaged_foreign_publication_is_disjoint(case).await;
        }
    });
}

async fn assert_damaged_foreign_publication_is_disjoint(case: &str) {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let goal_id = goal(root);
    let adoption = if case == "campaign posting" {
        draft_order_fixture::current_campaign(root, goal_id, "42").await
    } else {
        draft_order_fixture::retained_panta(root, goal_id).await
    };
    let reviews = Reviews::default();
    let initial = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
    let original_file = export(&initial);
    present_file(&reviews, root, original_file.clone()).unwrap();
    save_file(&reviews, root, original_file.clone()).unwrap();
    let original_receipt = encode(&check_file(root, original_file.clone()).unwrap()).unwrap();
    let advance = stage(
        root,
        request(&initial, initial.head.order.iter().rev().cloned().collect()),
    )
    .unwrap();
    settle(root, &advance).unwrap();
    let view = reopen(root, &initial);
    let unchanged = stage(root, request(&view, view.head.order.clone())).unwrap();
    let append = stage(
        root,
        request(&view, view.head.order.iter().rev().cloned().collect()),
    )
    .unwrap();
    let input = export(&view);
    present_file(&reviews, root, input.clone()).unwrap();

    if case == "campaign posting" {
        let foreign = draft_order_fixture::current_campaign(root, goal_id, "43").await;
        let Scope::Campaign(foreign) = foreign.scope else {
            unreachable!()
        };
        draft_order_fixture::edit_newest_campaign_publication(root, foreign, |row| {
            row["observation"]["identity"]["postingId"] = "42".into();
        });
    } else {
        let foreign_goal = if case == "Panta goal" {
            goal(root)
        } else {
            goal_id
        };
        let other =
            draft_order_fixture::new_panta_context(root, foreign_goal, campaign::now() + 600).await;
        let next = draft_order_fixture::prepare_panta_verification(root, foreign_goal, other).await;
        assert_eq!(
            draft_order_fixture::persist_panta_verification(root, &next, &"b".repeat(64))
                .await
                .unwrap()["status"],
            "verified"
        );
        draft_order_fixture::edit_panta_request(root, &next["requestId"], |row| {
            if case == "Panta goal" {
                row["goalId"] = goal_id.to_string().into();
            } else {
                let receipt = row.as_object_mut().unwrap();
                for key in [
                    "kind",
                    "operationId",
                    "verificationId",
                    "scope",
                    "authority",
                    "tenant",
                    "postingId",
                ] {
                    receipt.remove(key);
                }
            }
            row["observation"] = serde_json::json!([]);
        });
    }
    eprintln!("checking disjoint producer with damaged output: {case}");
    assert!(check_file(root, input.clone()).unwrap().document.is_none());
    assert_eq!(
        encode(&check_file(root, original_file).unwrap()).unwrap(),
        original_receipt
    );
    for order in [&unchanged, &append] {
        assert!(matches!(
            observe(root, order, None).advisory.unwrap().evidence,
            SourceEligibility::Current
        ));
    }
    assert!(matches!(
        settle(root, &unchanged).unwrap().outcome,
        SaveOutcome::Unchanged { .. }
    ));
    save_file(&reviews, root, input.clone()).unwrap();
    assert!(check_file(root, input).unwrap().document.is_some());
    assert!(matches!(
        settle(root, &append).unwrap().outcome,
        SaveOutcome::Committed { .. }
    ));
}

#[test]
fn file_markers_and_editor_mutations_preserve_the_winner_in_both_process_orders() {
    tauri::async_runtime::block_on(async {
        for legacy in [false, true] {
            for file_wins in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let root = dir.path();
                let adoption = draft_order_fixture::assessment_only(root, goal(root), "42").await;
                let reviews = Reviews::default();
                let reviewed = reviewed_synthetic_cv(root, &adoption, &reviews);
                let change = if legacy {
                    save_fixture(root, "legacy-operation.json", &reviewed.operation);
                    None
                } else {
                    let view = selected(root, &reviewed);
                    save_fixture(root, "file-input.json", &export(&view));
                    Some(
                        stage(
                            root,
                            request(&view, view.head.order.iter().rev().cloned().collect()),
                        )
                        .unwrap(),
                    )
                };
                let (action, point) = match (legacy, file_wins) {
                    (true, true) => ("save-legacy-file", "after-legacy-file-marker"),
                    (true, false) => ("outdated-legacy-file", "before-legacy-file-marker"),
                    (false, true) => ("save-draft-file", "after-draft-file-marker"),
                    (false, false) => ("outdated-draft-file", "before-draft-file-marker"),
                };
                let saver = PausedChild::start(root, action, point);
                if let Some(record) = change {
                    assert!(matches!(
                        settle(root, &record).unwrap().outcome,
                        SaveOutcome::Committed { .. }
                    ));
                } else {
                    assert_eq!(selected(root, &reviewed).head.ordinal, 1);
                }
                assert_eq!(material_counts(root).2, i64::from(file_wins && !legacy));
                assert!(reviews.check(root, &reviewed.operation).unwrap().is_none());
                saver.release();
                let receipt = reviews.check(root, &reviewed.operation).unwrap();
                if file_wins {
                    let saved = receipt.unwrap();
                    let origin = super::super::document_origin(
                        root,
                        &saved.file_version_id,
                        &saved.content_digest,
                    )
                    .unwrap();
                    let super::super::Origin::Generated { review } = origin else {
                        panic!("expected verified generated origin");
                    };
                    assert_eq!(review.operation, reviewed.operation);
                    assert_eq!(saved.content_digest, reviewed.content_digest);
                } else {
                    assert!(receipt.is_none());
                    assert!(!root.join("career-documents.sqlite3").exists());
                }
            }
        }
    });
}

#[test]
fn adopted_read_fences_protect_append_and_file_marker_in_either_process_order() {
    tauri::async_runtime::block_on(async {
        for panta in [false, true] {
            for file in [false, true] {
                for adoption_first in [false, true] {
                    let dir = tempfile::tempdir().unwrap();
                    let root = dir.path();
                    let goal_id = goal(root);
                    let adoption = if panta {
                        draft_order_fixture::retained_panta(root, goal_id).await
                    } else {
                        draft_order_fixture::assessment_only(root, goal_id, "42").await
                    };
                    let reviews = Reviews::default();
                    let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
                    let pending = stage(
                        root,
                        request(&view, view.head.order.iter().rev().cloned().collect()),
                    )
                    .unwrap();
                    save_fixture(root, "order-request.json", &pending);
                    save_fixture(root, "file-input.json", &export(&view));
                    let mut next = campaign::with_draft_evidence(
                        root,
                        adoption.scope,
                        adoption.assessment,
                        |evidence| Ok(evidence.observation),
                    )
                    .unwrap();
                    next.verification_id = Uuid::new_v4();
                    next.observed_at += 1;
                    save_fixture(root, "next-adoption.json", &(goal_id, next));

                    let action = match (file, adoption_first) {
                        (true, true) => "stale-draft-file",
                        (true, false) => "save-draft-file",
                        (false, true) => "stale-order",
                        (false, false) => "settle",
                    };
                    // The file actor must finish presenting before its Save pauses.
                    let point = if adoption_first {
                        "before-adopted-read"
                    } else {
                        "held-adopted-read"
                    };
                    let editor = PausedChild::start(root, action, point);
                    if adoption_first {
                        succeeded(child(root, "adopt-next"));
                        editor.release();
                        assert_eq!(material_counts(root), (1, 1, 0));
                        assert!(!root.join("career-documents.sqlite3").exists());
                    } else {
                        let writer =
                            PausedChild::start(root, "adoption-held", "before-adoption-commit");
                        assert!(root.join("goal-vacancies.sqlite3-journal").is_file());
                        writer.release();
                        editor.release();
                        assert_eq!(
                            material_counts(root),
                            if file { (1, 1, 1) } else { (2, 2, 0) }
                        );
                        succeeded(child(root, "adopt-next"));
                    }
                }
            }
        }
    });
}

#[test]
fn saved_panta_read_reservation_allows_bounded_append_and_file_marker() {
    tauri::async_runtime::block_on(async {
        for file in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let goal_id = goal(root);
            let adoption = draft_order_fixture::retained_panta(root, goal_id).await;
            let reviews = Reviews::default();
            let view = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
            let order = view.head.order.iter().rev().cloned().collect();
            save_fixture(
                root,
                "order-request.json",
                &stage(root, request(&view, order)).unwrap(),
            );
            save_fixture(root, "file-input.json", &export(&view));
            let saved = draft_order_fixture::saved_panta_anchor(root, goal_id);
            save_fixture(root, "saved-panta-anchor.json", &saved);
            let vacancy = root.join("goal-vacancies.sqlite3");
            let before = fs::read(&vacancy).unwrap();
            let reservation = PausedChild::start(root, "hold-panta-reservation", "panta-reserved");
            assert!(!root.join("goal-vacancies.sqlite3-journal").exists());
            succeeded(child(root, if file { "save-draft-file" } else { "settle" }));
            assert_eq!(before, fs::read(&vacancy).unwrap());
            reservation.release();
            assert_eq!(
                material_counts(root),
                if file { (1, 1, 1) } else { (2, 2, 0) }
            );
        }
    });
}

#[test]
fn cold_history_recovers_the_original_committed_receipt_after_source_loss() {
    tauri::async_runtime::block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::assessment_only(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let reviewed = reviewed_synthetic_cv(root, &adoption, &reviews);
        let view = selected(root, &reviewed);
        let pending = stage(
            root,
            request(&view, view.head.order.iter().rev().cloned().collect()),
        )
        .unwrap();
        save_fixture(root, "order-request.json", &pending);
        save_fixture(
            root,
            "history-anchor.json",
            &HistoryAnchor {
                goal_id,
                review: reviewed.operation,
            },
        );
        succeeded(child(root, "settle"));
        fs::rename(
            root.join("goal-vacancies.sqlite3"),
            root.join("retained-synthetic-source"),
        )
        .unwrap();
        succeeded(child(root, "read-committed-history"));
    });
}

#[test]
fn campaign_order_subprocess() {
    let Some(root) = std::env::var_os(CHILD_ROOT) else {
        return;
    };
    let root = Path::new(&root);
    let action = std::env::var(CHILD_ACTION).unwrap();
    match action.as_str() {
        "observe" => {
            let save: OrderSave =
                serde_json::from_slice(&fs::read(root.join("order-request.json")).unwrap())
                    .unwrap();
            assert!(matches!(
                observe(root, &save, None).observation,
                Observation::Unavailable
            ));
        }
        "settle" | "stale-order" => {
            let save: OrderSave = load_fixture(root, "order-request.json");
            let result = settle(root, &save);
            if action == "stale-order" {
                assert!(matches!(result, Err(Error::StaleEvidence)));
                return;
            }
            assert!(matches!(
                result.unwrap().outcome,
                SaveOutcome::Committed { .. }
            ));
        }
        "expire-bound-takeover" | "expire-bound-append" | "expire-bound-unchanged" => {
            let clock = || {
                let expiry: i64 = load_fixture(root, "expires-at.json");
                if root.join("synthetic-expiry-crossed.json").is_file() {
                    expiry
                } else {
                    expiry - 1
                }
            };
            if action == "expire-bound-takeover" {
                let review: Operation = load_fixture(root, "legacy-operation.json");
                let stored = super::super::lookup(root, &review).unwrap().unwrap();
                let context = DraftScope::from_material(&stored.draft).unwrap().context;
                assert!(matches!(
                    take_over_at_commit(root, TakeOverInput { context, review }, clock),
                    Err(Error::StaleEvidence)
                ));
            } else {
                let order: OrderSave = load_fixture(root, "order-request.json");
                assert!(matches!(
                    save_at_commit(root, save_input(&order), clock),
                    Err(Error::StaleEvidence)
                ));
            }
        }
        "read-committed-history" => {
            let request: OrderSave = load_fixture(root, "order-request.json");
            let anchor: HistoryAnchor = load_fixture(root, "history-anchor.json");
            let materials = root.join(super::super::FILE);
            let bytes = fs::read(&materials).unwrap();
            let recovered = observe(root, &request, Some(anchor));
            let receipt = recovered.save.unwrap();
            assert!(recovered.advisory.is_none());
            assert!(matches!(receipt.outcome, SaveOutcome::Committed { .. }));
            assert_eq!(settle(root, &request).unwrap(), receipt);
            assert_eq!(material_counts(root), (2, 2, 0));
            assert_eq!(bytes, fs::read(materials).unwrap());
            assert!(!root.join("goal-vacancies.sqlite3").exists());
        }
        "read-earlier-packet" => {
            let earlier: EarlierPacket = load_fixture(root, "earlier-packet.json");
            let file: ExportInput = load_fixture(root, "file-input.json");
            assert!(check_file(root, file).unwrap().document.is_some());
            assert_earlier_packet(root, &earlier);
        }
        "save-draft-file" | "stale-draft-file" | "outdated-draft-file" => {
            let input: ExportInput = load_fixture(root, "file-input.json");
            let reviews = Reviews::default();
            PRESENTING_FILE.set(true);
            let presented = present_file(&reviews, root, input.clone());
            PRESENTING_FILE.set(false);
            presented.unwrap();
            let result = save_file(&reviews, root, input.clone());
            match action.as_str() {
                "stale-draft-file" => assert!(matches!(result, Err(Error::StaleEvidence))),
                "outdated-draft-file" => assert!(matches!(result, Err(Error::StaleParent))),
                _ => {
                    let receipt = result.unwrap();
                    let FileOrigin::Generated { review } = receipt.origin;
                    assert_eq!(review, input.revision);
                }
            }
        }
        "save-legacy-file" | "outdated-legacy-file" => {
            let operation: Operation = load_fixture(root, "legacy-operation.json");
            let reviews = Reviews::default();
            assert!(matches!(
                reviews.present(root, &operation).unwrap().state,
                super::super::State::Reviewed
            ));
            let result = reviews.save(root, &operation);
            if action == "outdated-legacy-file" {
                assert!(matches!(result, Err(Error::DraftOwnsReview)));
            } else {
                assert!(result.is_ok());
            }
        }
        "adopt-next" | "adoption-held" => {
            let (goal, observation): (
                Uuid,
                crate::vacancy_assessment::official_observation::OfficialObservation,
            ) = load_fixture(root, "next-adoption.json");
            let result = VacancyStore::new(root).adopt_official(&goal.to_string(), &observation);
            if action == "adoption-held" {
                assert!(matches!(result, Err(error) if error.code == "store_unavailable"));
            } else {
                assert!(result.is_ok());
            }
        }
        "persist-panta-publication" | "held-panta-publication" => {
            let next: serde_json::Value = load_fixture(root, "panta-publication.json");
            let result = tauri::async_runtime::block_on(
                draft_order_fixture::persist_panta_verification(root, &next, &"b".repeat(64)),
            );
            if action == "held-panta-publication" {
                assert!(matches!(result, Err(Error::StoreUnavailable)));
            } else {
                assert_eq!(result.unwrap()["status"], "verified");
            }
        }
        "hold-panta-reservation" => {
            let anchor: campaign::panta_source::Anchor =
                load_fixture(root, "saved-panta-anchor.json");
            campaign::panta_source::with_rejoined(root, &anchor, || {
                pause_at(root, "panta-reserved");
                Ok(())
            })
            .unwrap();
        }
        "hold-goal-journal" => {
            let goal: Uuid = load_fixture(root, "goal-id.json");
            let mut db = Connection::open(root.join("goals.sqlite3")).unwrap();
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            tx.execute(
                "UPDATE goals SET title=? WHERE id=?",
                params!["Unsettled synthetic goal", goal.to_string()],
            )
            .unwrap();
            pause_at(root, "goal-journal");
            tx.rollback().unwrap();
        }
        "interrupt-upgrade" => {
            let mut bound = store(root, true).unwrap().unwrap();
            let tx = bound
                .db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            upgrade(&tx).unwrap();
            tx.cache_flush().unwrap();
            assert!(
                root.join(format!("{}-journal", super::super::FILE))
                    .is_file()
            );
            std::process::exit(86);
        }
        "recover-offline-upgrade-copy" => {
            let db = Connection::open_with_flags(
                root.join(super::super::FILE),
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                    | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
            .unwrap();
            let integrity: String = db
                .pragma_query_value(None, "integrity_check", |r| r.get(0))
                .unwrap();
            assert_eq!(integrity, "ok");
            assert_eq!(schema_version(&db).unwrap(), (super::super::APP, 1, 1));
        }
        "seed-disposable-desktop" => {
            assert!(
                fs::read_dir(root).unwrap().next().is_none(),
                "use an empty disposable desktop profile"
            );
            tauri::async_runtime::block_on(async {
                let goal = goal(root);
                let adoption = draft_order_fixture::assessment_only(root, goal, "42").await;
                let facts = vec![
                    fact(root, "Checked incoming stock.\nRecorded the count."),
                    fact(root, "Prepared dispatch labels."),
                    fact(root, "Loaded the transport crates."),
                ];
                let reviews = Reviews::default();
                let letter = reviews
                    .review(root, material(&adoption, Kind::Letter, facts.clone()))
                    .unwrap();
                let letter = reviews.save(root, &letter.operation).unwrap();
                let cv = reviews
                    .review(root, material(&adoption, Kind::Cv, facts))
                    .unwrap();
                let context = DraftScope::from_material(&cv.draft).unwrap().context;
                println!(
                    "{}",
                    serde_json::json!({"goal":goal,"context":context,"cv":cv.operation,"letter":letter})
                );
            });
        }
        _ => panic!("unknown synthetic action"),
    }
}

fn succeeded(output: std::process::Output) {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
}

#[test]
fn live_materials_journal_holds_cold_check_then_exact_request_commits_once() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::assessment_only(root, goal_id, "42").await;
        let facts = vec![fact(root, "Packed cartons."), fact(root, "Counted stock.")];
        let reviews = Reviews::default();
        let reviewed = reviews
            .review(root, material(&adoption, Kind::Cv, facts))
            .unwrap();
        let view = selected(root, &reviewed);
        let order: Vec<_> = view.head.order.iter().rev().cloned().collect();
        let pending = stage(root, request(&view, order.clone())).unwrap();
        let rival = stage(root, request(&view, order)).unwrap();
        fs::write(
            root.join("order-request.json"),
            serde_json::to_vec(&pending).unwrap(),
        )
        .unwrap();
        {
            let mut db = Connection::open(root.join(super::super::FILE)).unwrap();
            let tx = db
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .unwrap();
            tx.execute("UPDATE cv_drafts SET head=?", [Uuid::new_v4().to_string()])
                .unwrap();
            assert!(
                root.join(format!("{}-journal", super::super::FILE))
                    .is_file()
            );
            succeeded(child(root, "observe"));
            tx.rollback().unwrap();
        }
        let original = observe(root, &pending, None);
        assert!(matches!(
            original.advisory.unwrap().evidence,
            SourceEligibility::Current
        ));
        succeeded(child(root, "settle"));
        assert!(matches!(settle(root, &rival), Err(Error::StaleParent)));
        let recovered = observe(root, &pending, None);
        let receipt = recovered.save.unwrap();
        assert!(recovered.advisory.is_none());
        assert_eq!(settle(root, &pending).unwrap(), receipt);
        assert_eq!(material_counts(root), (2, 2, 0));
    });
}

#[test]
fn interrupted_upgrade_recovers_only_the_offline_copy_and_keeps_legacy_custody() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal_id = goal(root);
        let adoption = draft_order_fixture::assessment_only(root, goal_id, "42").await;
        let reviews = Reviews::default();
        let facts = vec![fact(root, "Prepared the shipment.")];
        let legacy = reviews
            .review(root, material(&adoption, Kind::Cv, facts.clone()))
            .unwrap();
        let saved = reviews.save(root, &legacy.operation).unwrap();
        let reviewed = reviews
            .review(root, material(&adoption, Kind::Cv, facts.clone()))
            .unwrap();
        let pending = reviews
            .review(root, material(&adoption, Kind::Cv, facts))
            .unwrap();
        let leaf = super::super::FILE;
        let journal = format!("{leaf}-journal");
        let pre = fs::read(root.join(leaf)).unwrap();
        {
            let bound = store(root, true).unwrap().unwrap();
            bound
                .db
                .execute(
                    "UPDATE material_reviews SET save_attempted=1 WHERE operation=?",
                    [pending.operation.operation_id.to_string()],
                )
                .unwrap();
        }
        let legacy_bytes = fs::read(root.join(leaf)).unwrap();
        assert_ne!(legacy_bytes, pre);
        let prior_rows = |dir: &Path| {
            let bound = store(dir, false).unwrap().unwrap();
            bound.db.prepare("SELECT operation,record,docx,content_digest,save_attempted FROM material_reviews ORDER BY operation").unwrap()
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Vec<u8>>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?)))
                .unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap()
        };
        let rows = prior_rows(root);
        assert!(matches!(
            write(root, |_| Err::<(), _>(Error::ReviewUnavailable)),
            Err(Error::ReviewUnavailable)
        ));
        assert_eq!(fs::read(root.join(leaf)).unwrap(), legacy_bytes);
        assert_eq!(prior_rows(root), rows);
        let interrupted = child(root, "interrupt-upgrade");
        assert_eq!(
            interrupted.status.code(),
            Some(86),
            "{}",
            String::from_utf8_lossy(&interrupted.stdout)
        );
        let original_db = fs::read(root.join(leaf)).unwrap();
        let original_journal = fs::read(root.join(&journal)).unwrap();
        assert_ne!(original_db, legacy_bytes);
        assert!(!root.join(format!("{leaf}-wal")).exists());
        assert!(!root.join(format!("{leaf}-shm")).exists());
        assert!(matches!(store(root, false), Err(Error::StoreUnavailable)));
        assert!(matches!(store(root, true), Err(Error::StoreUnavailable)));

        let repaired = tempfile::tempdir().unwrap();
        let repaired = repaired.path();
        for name in [
            leaf,
            journal.as_str(),
            "career-documents.sqlite3",
            "campaigns.sqlite3",
            "career-profile.sqlite3",
            "goal-vacancies.sqlite3",
            "goals.sqlite3",
        ] {
            fs::copy(root.join(name), repaired.join(name)).unwrap();
        }
        assert_eq!(fs::read(repaired.join(leaf)).unwrap(), original_db);
        assert_eq!(fs::read(repaired.join(&journal)).unwrap(), original_journal);
        succeeded(child(repaired, "recover-offline-upgrade-copy"));
        assert!(!repaired.join(&journal).exists());
        assert_eq!(prior_rows(repaired), rows);
        assert_eq!(
            reviews
                .check(repaired, &legacy.operation)
                .unwrap()
                .unwrap()
                .file_version_id,
            saved.file_version_id
        );
        let view = selected(repaired, &reviewed);
        assert_eq!(view.head.ordinal, 1);
        assert_eq!(prior_rows(repaired), rows);
        {
            let db = store(repaired, false).unwrap().unwrap();
            assert_eq!(schema_version(&db.db).unwrap().1, 2);
            // The previous reader's exact header and table-count check refuses v2.
            assert_ne!(schema_version(&db.db).unwrap(), (super::super::APP, 1, 1));
        }
        assert_eq!(fs::read(root.join(leaf)).unwrap(), original_db);
        assert_eq!(fs::read(root.join(&journal)).unwrap(), original_journal);
    });
}
