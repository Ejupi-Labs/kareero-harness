use super::super::schema_version;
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
    fact_with_source(root, contribution, "Synthetic work log")
}

fn fact_with_source(root: &Path, contribution: &str, source: &str) -> FactChoice {
    let confirmation = ConfirmationInput {
        request_id: Uuid::new_v4().to_string(),
        fact_id: None,
        expected_revision: None,
        kind: "employment".into(),
        contribution: contribution.into(),
        source: source.into(),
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
    let mut remaining = xml.as_str();
    for &phrase in phrases {
        let (_, after) = remaining
            .split_once(phrase)
            .expect("unexpected paragraph order");
        remaining = after;
    }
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
    static INTERRUPT_AFTER_FIRST_MATERIALS_DDL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(in crate::campaign_materials) fn interrupt_after_first_materials_ddl_if_requested(
    db: &Connection,
) {
    if !INTERRUPT_AFTER_FIRST_MATERIALS_DDL.replace(false) {
        return;
    }
    assert!(!db.is_autocommit());
    // The CV wording predecessor has eight catalogue objects. Its first new
    // table stores letter revisions; the request table does not exist yet.
    assert_eq!(schema_version(db).unwrap(), (super::super::APP, 3, 9));
    let revision_count: i64 = db
        .query_row("SELECT count(*) FROM letter_draft_revisions", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(revision_count, 0);
    let request_tables: i64 = db
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name='letter_draft_saves'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(request_tables, 0);
    db.cache_flush().unwrap();
    std::process::exit(87);
}

pub(in crate::campaign_materials) fn interrupt_letter_file_claim(
    root: &Path,
    db: &Connection,
    point: &str,
) {
    if std::env::var_os(CHILD_ROOT).as_deref() != Some(root.as_os_str())
        || std::env::var(CHILD_ACTION).as_deref() != Ok(point)
    {
        return;
    }
    assert!(!db.is_autocommit());
    if point == "before-file-upgrade" {
        assert_eq!(
            storage_schema::recognize(db).unwrap(),
            storage_schema::Catalogue::LetterDraft
        );
        std::process::exit(89);
    }
    assert_eq!(
        storage_schema::recognize(db).unwrap(),
        storage_schema::Catalogue::AuthoredFiles
    );
    let claims: i64 = db
        .query_row("SELECT count(*) FROM letter_file_claims", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(claims, i64::from(point == "after-file-insert"));
    db.cache_flush().unwrap();
    std::process::exit(if claims == 0 { 90 } else { 91 });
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
        assert!(Instant::now() < deadline, "barrier did not signal");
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
fn saved_cv_receipt_and_history_keep_frozen_panta_binding_after_current_vacancy_changes() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal = goal(root);
        let adoption = draft_order_fixture::retained_panta(root, goal).await;
        let Scope::Panta { context, .. } = adoption.scope else {
            panic!("expected a retained Panta context");
        };
        let reviews = Reviews::default();
        let original = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let input = export(&original);
        present_file(&reviews, root, input.clone()).unwrap();
        let receipt = save_file(&reviews, root, input).unwrap();
        let baseline = read_historical_saved_cv(root, SavedCvEntry::Receipt(&receipt)).unwrap();

        let reversed = original.head.order.iter().rev().cloned().collect();
        let next = stage(root, request(&original, reversed)).unwrap();
        settle(root, &next).unwrap();
        assert_ne!(reopen(root, &original).head.operation, receipt.revision);

        let newer = draft_order_fixture::prepare_panta_verification(root, goal, context).await;
        let verified =
            draft_order_fixture::persist_panta_verification(root, &newer, &"b".repeat(64))
                .await
                .unwrap();
        let mut observation: crate::vacancy_assessment::official_observation::OfficialObservation =
            serde_json::from_value(verified["observation"].clone()).unwrap();
        // Both fixture publications can be recorded in the same clock tick.
        observation.observed_at = original.binding.scope.publication.observed_at + 1;
        VacancyStore::new(root)
            .adopt_official(&goal.to_string(), &observation)
            .unwrap();
        let current =
            crate::assessment_store::existing_adopted_choice(root, &adoption.selection).unwrap();
        assert_ne!(current.selection, adoption.selection);

        let stores = || {
            let mut files: Vec<_> = fs::read_dir(root)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "sqlite3"))
                .map(|path| (path.clone(), fs::read(path).unwrap()))
                .collect();
            files.sort_unstable_by(|a, b| a.0.cmp(&b.0));
            files
        };
        let before = stores();
        let history = Reviews::default()
            .list_goal(root, goal, None, Some(receipt.revision.operation_id))
            .unwrap();
        let [saved] = history.reviews.as_slice() else {
            panic!("expected the exact original CV from goal History");
        };
        let anchor = HistoryAnchor {
            goal_id: goal,
            review: saved.operation.clone(),
        };
        let document = saved.document.as_ref().unwrap();
        let receipt_read = read_historical_saved_cv(root, SavedCvEntry::Receipt(&receipt)).unwrap();
        let history_read = read_historical_saved_cv(
            root,
            SavedCvEntry::History {
                anchor: &anchor,
                document,
            },
        )
        .unwrap();
        assert_eq!(receipt_read.version.binding(), baseline.version.binding());
        assert_eq!(history_read.version.binding(), baseline.version.binding());
        assert_eq!(receipt_read.adoption, baseline.adoption);
        assert_eq!(history_read.adoption, baseline.adoption);
        assert_eq!(stores(), before);
        assert!(matches!(
            campaign::with_draft_evidence(root, adoption.scope, adoption.assessment, |_| Ok(())),
            Err(campaign::Error::StaleRevision)
        ));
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
            reviews.review_at_commit(root, next.clone(), None, || expires_at - 1),
            Err(Error::StoreUnavailable)
        ));
        reader.execute_batch("ROLLBACK").unwrap();
        assert!(matches!(
            reviews.review_at_commit(root, next.clone(), None, || expires_at),
            Err(Error::StaleRevision)
        ));
        assert!(
            super::super::recorded_review(root, goal_id, next_id)
                .unwrap()
                .is_none()
        );

        let next = reviews
            .review_at_commit(root, next, None, || expires_at - 1)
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
        #[cfg(unix)]
        action if action.starts_with("profile-order-") => {
            authored_storage::profile_order::run(root, action)
        }
        "before-file-upgrade" | "after-file-upgrade" | "after-file-insert" => {
            if !authored_storage::authored_letter_file_claims::save_detailed_letter(root) {
                authored_storage::authored_letter_file_claims::admit_controlled_file(root);
            }
        }
        "save-detailed-letter" => {
            assert!(authored_storage::authored_letter_file_claims::save_detailed_letter(root));
        }
        "settle-authored-letter-file" => {
            let input = load_fixture(root, "reviewed-letter-file.json");
            let result =
                crate::campaign_materials::letter_draft::file_claims::finish(root, &input).unwrap();
            assert!(matches!(
                result,
                crate::campaign_materials::letter_draft::file_claims::FileStatus::Saved(_)
            ));
        }
        "materials-letter"
        | "materials-letter-lost-admission"
        | "materials-letter-malformed"
        | "materials-interrupt-upgrade"
        | "materials-interrupt-after-first-ddl" => {
            let input = load_fixture(root, "materials-letter-input.json");
            if action == "materials-interrupt-after-first-ddl" {
                INTERRUPT_AFTER_FIRST_MATERIALS_DDL.set(true);
            }
            if action == "materials-interrupt-upgrade" {
                observe_next_commit(root, |db, _| {
                    assert_eq!(
                        storage_schema::recognize(db).unwrap(),
                        storage_schema::Catalogue::Authored
                    );
                    let pending: i64 = db.query_row("SELECT count(*) FROM letter_draft_saves WHERE json_extract(outcome,'$.status')='pending'", [], |row| row.get(0)).unwrap();
                    assert_eq!(pending, 1);
                    db.cache_flush().unwrap();
                    std::process::exit(86);
                });
            }
            let save = crate::campaign_materials::letter_draft::save_at_admission(
                root,
                input,
                || {
                    if action == "materials-letter-lost-admission" {
                        std::process::exit(19);
                    }
                },
                crate::campaign::now,
            );
            if action == "materials-letter-malformed" {
                assert_eq!(save.unwrap_err(), Error::StoreUnavailable);
            } else {
                assert_eq!(
                    serde_json::to_value(save.unwrap()).unwrap()["outcome"]["status"],
                    "saved"
                );
            }
        }
        "materials-cv" | "materials-cv-stale" | "materials-cv-lost-admission" => {
            let result = wording::stage(root, load_fixture(root, "materials-cv-input.json"));
            if action == "materials-cv-stale" {
                assert_eq!(result.unwrap_err(), Error::StaleParent);
            } else {
                assert_eq!(result.unwrap().outcome, wording::Outcome::Pending);
                if action == "materials-cv-lost-admission" {
                    std::process::exit(19);
                }
            }
        }
        "repeat-wording-admission" | "repeat-wording-settlement" => {
            let actual = if action == "repeat-wording-admission" {
                wording::stage(root, load_fixture(root, "wording-stage.json"))
            } else {
                wording::commit(root, load_fixture(root, "wording-commit.json"))
            }
            .unwrap();
            let expected: serde_json::Value = load_fixture(root, "wording-expected-replay.json");
            assert_eq!(serde_json::to_value(actual).unwrap(), expected);
        }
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
        "complete-word-save-without-reply" => {
            let input: ExportInput = load_fixture(root, "file-input.json");
            let reviews = Reviews::default();
            let presented = present_file(&reviews, root, input.clone()).unwrap();
            assert_eq!(presented.binding, input.binding());
            assert_eq!(presented.revision, input.revision);
            assert!(matches!(
                presented.review.state,
                super::super::State::Reviewed
            ));
            assert!(presented.review.document.is_none());
            drop(save_file(&reviews, root, input).unwrap());
            println!("\n{COMPLETED_WORD_SAVE}");
        }
        "check-completed-word-save" => {
            let input: ExportInput = load_fixture(root, "file-input.json");
            check_completed_word_save(root, input);
            println!("\n{CHECKED_COMPLETED_WORD_SAVE}");
        }
        "read-older-authored-file" => {
            let input: ExportInput = load_fixture(root, "file-input.json");
            let expected: String = load_fixture(root, "file-version.json");
            let goal = Uuid::parse_str(&input.scope.context.selection.goal_id).unwrap();
            let history = super::super::recorded_review(root, goal, input.revision.operation_id)
                .unwrap()
                .unwrap();
            assert!(matches!(history.state, super::super::State::Saved));
            assert_eq!(history.operation, input.revision);
            assert_eq!(history.document.unwrap().file_version_id, expected);
            let receipt = check_file(root, input).unwrap();
            assert_eq!(receipt.document.unwrap().file_version_id, expected);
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
            storage_schema::ensure_cv_drafts(&tx, || Ok(())).unwrap();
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
        SOURCED_CV_SEED_ACTION => seed_disposable_sourced_cv(root),
        PANTA_SOURCED_CV_SEED_ACTION => seed_disposable_panta_sourced_cv(root),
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

const SOURCED_CV_SEED_ACTION: &str = "seed-disposable-sourced-cv";
const SOURCED_CV_SEED_SCHEMA: &str = "installed-sourced-cv-seed-v1";
const SOURCED_CV_SENTENCE: &str = "I checked 12 deliveries on 8 March 2024.";
const SOURCED_CV_SOURCES: [&str; 2] = ["Warehouse shift note A", "Warehouse shift note B"];
const PANTA_SOURCED_CV_SEED_ACTION: &str = "seed-disposable-panta-sourced-cv";
const PANTA_SOURCED_CV_SEED_SCHEMA: &str = "installed-panta-sourced-cv-seed-v1";
const PANTA_SOURCED_CV_NAMESAKE: &str = "3e4be417-5d1b-4797-a7fe-48ef6c20f5aa";
const PANTA_SOURCED_CV_CHOSEN: &str = "280cdf28-5512-45da-94fa-bada56fdd88f";

// The installed visit consumes this one private receipt after the producer exits.
// Read the actual stored grants rather than deriving a new expiry from the clock.
fn sourced_cv_publication(
    db: &Connection,
    goal_id: Uuid,
    posting: &str,
    adoption: &draft_order_fixture::Adoption,
) -> serde_json::Value {
    let Scope::Campaign(campaign_id) = &adoption.scope else {
        panic!("expected a campaign publication");
    };
    let lookup = |id: &str| -> serde_json::Value {
        let raw: String = db
            .query_row("SELECT receipt FROM requests WHERE id=?1", [id], |row| {
                row.get(0)
            })
            .unwrap();
        serde_json::from_str(&raw).unwrap()
    };
    let assessment = lookup(&adoption.assessment.to_string());
    let assessment_review_id = assessment["assessmentOnlyReviewId"].as_str().unwrap();
    let assessment_review = lookup(assessment_review_id);
    let assessment_scope = &assessment_review["assessmentOnly"];
    assert_eq!(assessment_review["kind"], "retained_assessment_review");
    assert_eq!(assessment_scope["goalId"], json!(goal_id));
    assert_eq!(assessment_scope["campaignId"], json!(campaign_id));
    let observation = &assessment_review["observation"];
    assert_eq!(
        assessment_scope["verificationId"],
        observation["verificationId"]
    );
    assert_eq!(observation["identity"]["authority"], "greenhouse");
    assert_eq!(observation["identity"]["tenant"], "synthetic");
    assert_eq!(observation["identity"]["postingId"], posting);
    assert_eq!(observation["title"], "Synthetic warehouse role");
    assert_eq!(
        observation["sourceUrl"],
        json!(format!(
            "https://boards.greenhouse.io/synthetic/jobs/{posting}"
        ))
    );

    let mut statement = db
        .prepare(
            "SELECT receipt FROM requests WHERE json_extract(receipt,'$.kind')='retained_vacancy_adoption'
         AND json_extract(receipt,'$.adoptAssessmentOnly.goalId')=?1
         AND json_extract(receipt,'$.adoptAssessmentOnly.campaignId')=?2
         AND json_extract(receipt,'$.adoptAssessmentOnly.assessmentId')=?3 LIMIT 2",
        )
        .unwrap();
    let records = statement
        .query_map(
            params![
                goal_id.to_string(),
                campaign_id.to_string(),
                adoption.assessment.to_string()
            ],
            |row| row.get::<_, String>(0),
        )
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let [raw] = records.as_slice() else {
        panic!("expected one retained adoption");
    };
    let adopted: serde_json::Value = serde_json::from_str(raw).unwrap();
    assert_eq!(adopted["status"], "adopted");
    assert_eq!(adopted["selection"], json!(adoption.selection));
    assert_eq!(adopted["eligibility"]["observationRevision"], *observation);
    let adoption_review_id = adopted["reviewId"].as_str().unwrap();
    let adoption_review = lookup(adoption_review_id);
    assert_eq!(adoption_review["kind"], "retained_vacancy_adoption_review");
    assert_eq!(
        adoption_review["adoptAssessmentOnly"],
        adopted["adoptAssessmentOnly"]
    );
    assert_eq!(adoption_review["reviewDigest"], adopted["reviewDigest"]);
    let assessment_expires = assessment_scope["expiresAt"].as_i64().unwrap();
    let adoption_expires = adopted["adoptAssessmentOnly"]["expiresAt"]
        .as_i64()
        .unwrap();
    json!({
        "campaignId": campaign_id,
        "assessmentId": adoption.assessment,
        "assessmentReviewId": assessment_review_id,
        "adoptionReviewId": adoption_review_id,
        "adoptionId": adopted["adoptionId"],
        "assessmentExpiresAt": assessment_expires,
        "adoptionExpiresAt": adoption_expires,
        "selection": adoption.selection,
        "observation": observation,
    })
}

fn assert_empty_seed_root(root: &Path) {
    assert!(root.is_absolute() && root.canonicalize().unwrap().as_path() == root);
    assert!(
        fs::read_dir(root).unwrap().next().is_none(),
        "use an empty disposable desktop profile"
    );
}

fn seed_sourced_cv_materials(
    root: &Path,
    chosen: &draft_order_fixture::Adoption,
) -> (Review, super::super::StoredDocument, DraftView) {
    let contribution = format!("{SOURCED_CV_SENTENCE}\n\n{SOURCED_CV_SENTENCE}");
    let facts: Vec<_> = SOURCED_CV_SOURCES
        .iter()
        .map(|source| fact_with_source(root, &contribution, source))
        .collect();
    let reviews = Reviews::default();
    let letter = reviews
        .review(root, material(chosen, Kind::Letter, facts.clone()))
        .unwrap();
    let letter_file = reviews.save(root, &letter.operation).unwrap();
    let cv = reviews
        .review(root, material(chosen, Kind::Cv, facts))
        .unwrap();
    let view = selected(root, &cv);
    assert_eq!(view.head.ordinal, 1);
    assert!(view.head.parent.is_none() && view.previous.is_none());
    assert!(view.review.draft.authored_wording.is_none());
    assert_eq!(view.head.order, order_for(&view.review.draft));
    let facts = &view.review.draft.facts;
    assert_eq!(facts.len(), 2);
    assert_ne!(facts[0].id, facts[1].id);
    assert_ne!(facts[0].revision, facts[1].revision);
    for (fact, source) in facts.iter().zip(SOURCED_CV_SOURCES) {
        assert_eq!(fact.source, source);
        assert_eq!(fact.contribution, contribution);
    }
    assert_eq!(material_counts(root), (2, 1, 0));
    let materials = store(root, false).unwrap().unwrap();
    assert_eq!(
        schema_version(&materials.db).unwrap(),
        (super::super::APP, 2, 7)
    );
    assert_eq!(
        materials
            .db
            .query_row("SELECT count(*) FROM cv_order_saves", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    (letter, letter_file, view)
}

fn seed_disposable_sourced_cv(root: &Path) {
    assert_empty_seed_root(root);
    tauri::async_runtime::block_on(async {
        let goal_id = goal(root);
        let namesake = draft_order_fixture::assessment_only(root, goal_id, "43").await;
        let chosen = draft_order_fixture::assessment_only(root, goal_id, "42").await;
        assert_ne!(chosen.selection, namesake.selection);
        let (letter, letter_file, view) = seed_sourced_cv_materials(root, &chosen);

        let db = Connection::open_with_flags(
            root.join("campaigns.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .unwrap();
        let namesake = sourced_cv_publication(&db, goal_id, "43", &namesake);
        let chosen = sourced_cv_publication(&db, goal_id, "42", &chosen);
        drop(db);
        assert_eq!(json!(view.binding.scope.publication), chosen["observation"]);
        let now = campaign::now();
        let valid_until = [&chosen, &namesake]
            .into_iter()
            .flat_map(|publication| {
                [
                    publication["assessmentExpiresAt"].as_i64().unwrap(),
                    publication["adoptionExpiresAt"].as_i64().unwrap(),
                ]
            })
            .min()
            .unwrap();
        assert!(valid_until > now && valid_until <= now + 600);
        // Single-thread libtest can print the selected test name on this line.
        // Keep the receipt on a complete line in either output layout.
        println!(
            "\n{}",
            json!({
                "schema": SOURCED_CV_SEED_SCHEMA,
                "goalId": goal_id,
                "goalTitle": "Synthetic warehouse goal",
                "chosen": chosen,
                "namesake": namesake,
                "validUntil": valid_until,
                "binding": view.binding,
                "root": view.root,
                "rootContentDigest": view.review.content_digest,
                "facts": view.review.draft.facts,
                "letter": {"operation": letter.operation, "file": letter_file},
            })
        );
    });
}

// The retained Panta requests have their own proof of an official publication.
fn sourced_panta_cv_publication(
    db: &Connection,
    goal_id: Uuid,
    posting: &str,
    adoption: &draft_order_fixture::Adoption,
) -> serde_json::Value {
    use crate::vacancy_assessment::official_observation::OfficialObservation;

    let Scope::Panta { goal, context } = adoption.scope else {
        panic!("expected a retained Panta publication");
    };
    assert_eq!(goal, goal_id);
    let lookup = |id: &serde_json::Value| -> serde_json::Value {
        let raw: String = db
            .query_row(
                "SELECT receipt FROM requests WHERE id=?1",
                [id.as_str().unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        serde_json::from_str(&raw).unwrap()
    };
    let exact = |kind: &str, field: &str, id: Uuid| -> serde_json::Value {
        let mut statement = db
            .prepare(
                "SELECT receipt FROM requests WHERE json_extract(receipt,'$.kind')=?1
             AND json_extract(receipt,?2)=?3 LIMIT 2",
            )
            .unwrap();
        let rows = statement
            .query_map(params![kind, field, id.to_string()], |row| {
                row.get::<_, String>(0)
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let [raw] = rows.as_slice() else {
            panic!("expected a unique retained Panta request");
        };
        serde_json::from_str(raw).unwrap()
    };

    let context_row = exact("local_evaluation_context", "$.contextId", context);
    let context_review = lookup(&context_row["reviewId"]);
    assert_eq!(context_row["goalId"], json!(goal_id));
    assert_eq!(context_row["revision"], 1);
    assert_eq!(context_row["status"], "authorized");
    assert_eq!(context_review["kind"], "local_evaluation_review");
    assert_eq!(context_review["input"]["contextId"], json!(context));
    assert_eq!(context_review["reviewDigest"], context_row["reviewDigest"]);

    let assessment = lookup(&json!(adoption.assessment));
    let assessment_review = lookup(&assessment["reviewId"]);
    let binding = &assessment_review["binding"];
    assert_eq!(assessment["kind"], "panta_local_assessment");
    assert_eq!(assessment["assessment"]["status"], "eligible");
    assert_eq!(assessment_review["kind"], "panta_local_assessment_review");
    assert_eq!(assessment["assessment"]["binding"], *binding);
    assert_eq!(binding["goalId"], json!(goal_id));
    assert_eq!(binding["contextId"], json!(context));
    assert_eq!(binding["contextRevision"], 1);
    assert_eq!(
        assessment["reviewDigest"],
        assessment_review["reviewDigest"]
    );

    let intake = lookup(&binding["operationId"]);
    let intake_review = lookup(&intake["reviewId"]);
    let verification = lookup(&binding["verificationId"]);
    let anchor = &intake["anchor"];
    assert_eq!(intake["kind"], "panta_source_occurrence");
    assert_eq!(intake["scope"]["contextId"], json!(context));
    assert_eq!(intake["goalId"], json!(goal_id));
    assert_eq!(intake_review["kind"], "panta_intake_review");
    assert_eq!(intake_review["anchor"], *anchor);
    assert_eq!(intake_review["reviewDigest"], intake["reviewDigest"]);
    assert_eq!(verification["kind"], "panta_official_read");
    assert_eq!(verification["status"], "verified");
    assert_eq!(verification["goalId"], json!(goal_id));
    assert_eq!(verification["operationId"], binding["operationId"]);
    assert_eq!(verification["verificationId"], binding["verificationId"]);

    let official: OfficialObservation =
        serde_json::from_value(verification["observation"].clone()).unwrap();
    assert!(official.validate());
    let observation = json!(ObservationVersion::from(&official));
    assert_eq!(official.identity.authority, "lever");
    assert_eq!(official.identity.tenant, "fixture");
    assert_eq!(official.identity.posting_id, posting);
    assert_eq!(official.title, "Synthetic warehouse role");
    assert_eq!(
        official.source_url,
        format!(
            "https://jobs.lever.co/fixture/{posting}?ref={}",
            anchor["retainedOperationId"].as_str().unwrap()
        )
    );
    assert_eq!(observation["sourceUrl"], anchor["sourceUrl"]);
    assert_eq!(observation, assessment_review["observation"]);
    assert_eq!(observation, assessment["assessment"]["observation"]);

    let adopted = exact(
        "panta_local_adoption",
        "$.assessmentId",
        adoption.assessment,
    );
    let adoption_review = lookup(&adopted["reviewId"]);
    assert_eq!(adopted["status"], "adopted");
    assert_eq!(adopted["goalId"], json!(goal_id));
    assert_eq!(adopted["selection"], json!(adoption.selection));
    assert_eq!(adopted["eligibility"]["observationRevision"], observation);
    assert_eq!(adoption_review["kind"], "panta_local_adoption_review");
    assert_eq!(
        adoption_review["input"]["assessmentId"],
        json!(adoption.assessment)
    );
    assert_eq!(adoption_review["input"]["expiresAt"], adopted["expiresAt"]);
    assert_eq!(adoption_review["reviewDigest"], adopted["reviewDigest"]);
    json!({
        "pantaContextId": context,
        "contextReviewId": context_row["reviewId"],
        "contextAuthorizationId": context_row["authorizationId"],
        "contextExpiresAt": context_review["input"]["expiresAt"],
        "intakeId": binding["operationId"],
        "intakeReviewId": intake["reviewId"],
        "intakeExpiresAt": intake_review["input"]["expiresAt"],
        "verificationId": binding["verificationId"],
        "assessmentId": adoption.assessment,
        "assessmentReviewId": assessment["reviewId"],
        "assessmentExpiresAt": assessment_review["input"]["expiresAt"],
        "adoptionReviewId": adopted["reviewId"],
        "adoptionId": adopted["adoptionId"],
        "adoptionExpiresAt": adopted["expiresAt"],
        "selection": adoption.selection,
        "observation": observation,
        "anchor": anchor,
    })
}

fn seed_disposable_panta_sourced_cv(root: &Path) {
    assert_empty_seed_root(root);
    tauri::async_runtime::block_on(async {
        let goal_id = goal(root);
        let namesake = draft_order_fixture::retained_panta_for_posting(
            root,
            goal_id,
            &format!("https://jobs.lever.co/fixture/{PANTA_SOURCED_CV_NAMESAKE}"),
        )
        .await;
        let chosen = draft_order_fixture::retained_panta_for_posting(
            root,
            goal_id,
            &format!("https://jobs.lever.co/fixture/{PANTA_SOURCED_CV_CHOSEN}"),
        )
        .await;
        assert_ne!(chosen.selection, namesake.selection);
        let (letter, letter_file, view) = seed_sourced_cv_materials(root, &chosen);
        let db = Connection::open_with_flags(
            root.join("campaigns.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .unwrap();
        let namesake =
            sourced_panta_cv_publication(&db, goal_id, PANTA_SOURCED_CV_NAMESAKE, &namesake);
        let chosen = sourced_panta_cv_publication(&db, goal_id, PANTA_SOURCED_CV_CHOSEN, &chosen);
        drop(db);
        assert_eq!(json!(view.binding.scope.publication), chosen["observation"]);
        let valid_until = [&chosen, &namesake]
            .into_iter()
            .flat_map(|publication| {
                [
                    "contextExpiresAt",
                    "intakeExpiresAt",
                    "assessmentExpiresAt",
                    "adoptionExpiresAt",
                ]
                .map(|field| publication[field].as_i64().unwrap())
            })
            .min()
            .unwrap();
        let now = campaign::now();
        assert!(valid_until > now && valid_until <= now + 600);
        println!(
            "\n{}",
            json!({
                "schema": PANTA_SOURCED_CV_SEED_SCHEMA,
                "goalId": goal_id,
                "goalTitle": "Synthetic warehouse goal",
                "chosen": chosen,
                "namesake": namesake,
                "validUntil": valid_until,
                "binding": view.binding,
                "root": view.root,
                "rootContentDigest": view.review.content_digest,
                "facts": view.review.draft.facts,
                "letter": {"operation": letter.operation, "file": letter_file},
            })
        );
    });
}

#[test]
fn installed_sourced_cv_seed_has_one_unedited_draft_and_two_bound_publications() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let output = child(&root, SOURCED_CV_SEED_ACTION);
    assert!(output.status.success(), "synthetic seed failed");
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    assert!(stdout.contains("1 passed"));
    let receipts: Vec<serde_json::Value> = stdout
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .collect();
    assert_eq!(receipts.len(), 1);
    let seed = &receipts[0];
    assert_eq!(seed["schema"], SOURCED_CV_SEED_SCHEMA);
    assert_eq!(seed["goalTitle"], "Synthetic warehouse goal");

    let binding: DraftBinding = serde_json::from_value(seed["binding"].clone()).unwrap();
    let goal_id = Uuid::parse_str(seed["goalId"].as_str().unwrap()).unwrap();
    assert_eq!(binding.scope.context.selection.goal_id, goal_id.to_string());
    assert_eq!(
        json!(binding.scope.context.assessment_id),
        seed["chosen"]["assessmentId"]
    );
    assert_eq!(
        json!(binding.scope.context.selection),
        seed["chosen"]["selection"]
    );
    assert_eq!(
        json!(binding.scope.publication),
        seed["chosen"]["observation"]
    );
    assert_ne!(seed["chosen"]["campaignId"], seed["namesake"]["campaignId"]);
    assert_ne!(seed["chosen"]["selection"], seed["namesake"]["selection"]);
    assert_eq!(
        seed["chosen"]["observation"]["title"],
        seed["namesake"]["observation"]["title"]
    );

    let campaign_file = root.join("campaigns.sqlite3");
    let before = fs::read(&campaign_file).unwrap();
    let db =
        Connection::open_with_flags(&campaign_file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let receipt = |id: &serde_json::Value| -> serde_json::Value {
        let raw: String = db
            .query_row(
                "SELECT receipt FROM requests WHERE id=?1",
                [id.as_str().unwrap()],
                |row| row.get(0),
            )
            .unwrap();
        serde_json::from_str(&raw).unwrap()
    };
    let mut expiries = Vec::new();
    for (name, posting) in [("chosen", "42"), ("namesake", "43")] {
        let published = &seed[name];
        assert_eq!(published["observation"]["identity"]["tenant"], "synthetic");
        assert_eq!(published["observation"]["identity"]["postingId"], posting);
        assert_eq!(
            published["observation"]["sourceUrl"],
            json!(format!(
                "https://boards.greenhouse.io/synthetic/jobs/{posting}"
            ))
        );
        assert_eq!(
            receipt(&published["assessmentId"])["assessmentOnlyReviewId"],
            published["assessmentReviewId"]
        );
        let assessment_review = receipt(&published["assessmentReviewId"]);
        let adoption = receipt(&published["adoptionId"]);
        let adoption_review = receipt(&published["adoptionReviewId"]);
        assert_eq!(adoption["reviewId"], published["adoptionReviewId"]);
        assert_eq!(adoption["selection"], published["selection"]);
        assert_eq!(assessment_review["observation"], published["observation"]);
        assert_eq!(
            adoption_review["adoptAssessmentOnly"],
            adoption["adoptAssessmentOnly"]
        );
        assert_eq!(
            assessment_review["assessmentOnly"]["expiresAt"],
            published["assessmentExpiresAt"]
        );
        assert_eq!(
            adoption["adoptAssessmentOnly"]["expiresAt"],
            published["adoptionExpiresAt"]
        );
        for key in ["assessmentExpiresAt", "adoptionExpiresAt"] {
            let expiry = published[key].as_i64().unwrap();
            assert!(expiry > campaign::now() && expiry <= campaign::now() + 600);
            expiries.push(expiry);
        }
    }
    assert_eq!(
        seed["validUntil"].as_i64().unwrap(),
        *expiries.iter().min().unwrap()
    );
    drop(db);
    assert_eq!(fs::read(&campaign_file).unwrap(), before);

    let view = read_draft(
        &root,
        ReadInput {
            context: binding.scope.context.clone(),
            draft_id: Some(binding.draft_id),
            review: None,
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(view.binding, binding);
    assert_eq!(json!(view.root), seed["root"]);
    assert_eq!(view.head.ordinal, 1);
    assert!(view.head.parent.is_none() && view.previous.is_none());
    assert_eq!(view.head.operation, view.root);
    assert_eq!(json!(view.review.content_digest), seed["rootContentDigest"]);
    assert_eq!(json!(view.review.draft.facts), seed["facts"]);
    assert!(view.review.draft.authored_wording.is_none());
    assert_eq!(view.head.order, order_for(&view.review.draft));
    let facts = &view.review.draft.facts;
    assert_eq!(facts.len(), 2);
    assert_ne!(facts[0].id, facts[1].id);
    assert_ne!(facts[0].revision, facts[1].revision);
    let expected_contribution = format!("{SOURCED_CV_SENTENCE}\n\n{SOURCED_CV_SENTENCE}");
    for (fact, source) in facts.iter().zip(SOURCED_CV_SOURCES) {
        assert_eq!(fact.source, source);
        assert_eq!(fact.contribution, expected_contribution);
        assert_eq!(fact.kind, "employment");
        assert!(ProfileFactStore::new(&root).list().unwrap().contains(fact));
        let paragraphs: Vec<_> = view
            .review
            .draft
            .paragraphs
            .iter()
            .filter(|paragraph| {
                matches!(&paragraph.provenance, super::super::Provenance::Fact { id, revision }
                if id == &fact.id && revision == &fact.revision)
            })
            .map(|paragraph| paragraph.text.as_str())
            .collect();
        assert_eq!(paragraphs, [SOURCED_CV_SENTENCE, SOURCED_CV_SENTENCE]);
    }
    assert_eq!(material_counts(&root), (2, 1, 0));
    let materials = store(&root, false).unwrap().unwrap();
    assert_eq!(
        schema_version(&materials.db).unwrap(),
        (super::super::APP, 2, 7)
    );
    assert_eq!(
        materials
            .db
            .query_row("SELECT count(*) FROM cv_order_saves", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop(materials);
    let letter: Operation = serde_json::from_value(seed["letter"]["operation"].clone()).unwrap();
    assert_eq!(
        json!(Reviews::default().check(&root, &letter).unwrap().unwrap()),
        seed["letter"]["file"]
    );
    assert_ne!(letter, view.root);
}

#[test]
fn installed_sourced_cv_seed_refuses_occupied_or_non_directory_roots() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let marker = root.join("existing");
    fs::write(&marker, b"synthetic existing file").unwrap();
    for path in [&root, &marker] {
        let output = child(path, SOURCED_CV_SEED_ACTION);
        assert!(!output.status.success());
        assert!(!String::from_utf8_lossy(&output.stdout).contains(SOURCED_CV_SEED_SCHEMA));
    }
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    assert_eq!(fs::read(&marker).unwrap(), b"synthetic existing file");
}

#[test]
fn installed_panta_sourced_cv_seed_supports_earlier_word_file_after_later_order() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let started = campaign::now();
    let output = child(&root, PANTA_SOURCED_CV_SEED_ACTION);
    assert!(output.status.success(), "synthetic Panta seed failed");
    let stdout = std::str::from_utf8(&output.stdout).unwrap();
    assert!(stdout.contains("1 passed"));
    let receipts: Vec<serde_json::Value> = stdout
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let [seed] = receipts.as_slice() else {
        panic!("expected one retained Panta seed receipt");
    };
    assert_eq!(seed["schema"], PANTA_SOURCED_CV_SEED_SCHEMA);
    assert_eq!(seed["goalTitle"], "Synthetic warehouse goal");
    let goal_id = Uuid::parse_str(seed["goalId"].as_str().unwrap()).unwrap();
    let binding: DraftBinding = serde_json::from_value(seed["binding"].clone()).unwrap();
    let view = read_draft(
        &root,
        ReadInput {
            context: binding.scope.context.clone(),
            draft_id: Some(binding.draft_id),
            review: None,
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(view.binding, binding);
    assert_eq!(binding.scope.context.campaign_id, None);
    assert_eq!(binding.scope.context.selection.goal_id, goal_id.to_string());
    assert_eq!(
        json!(binding.scope.context.panta_context_id),
        seed["chosen"]["pantaContextId"]
    );
    assert_eq!(
        json!(binding.scope.context.assessment_id),
        seed["chosen"]["assessmentId"]
    );
    assert_eq!(
        json!(binding.scope.context.selection),
        seed["chosen"]["selection"]
    );
    assert_eq!(
        json!(binding.scope.publication),
        seed["chosen"]["observation"]
    );
    assert_ne!(
        seed["chosen"]["pantaContextId"],
        seed["namesake"]["pantaContextId"]
    );
    assert_ne!(seed["chosen"]["selection"], seed["namesake"]["selection"]);

    let pending = crate::pending_source_store::list(&root, &goal_id.to_string()).unwrap();
    let vacancies = VacancyStore::new(&root).list(&goal_id.to_string()).unwrap();
    assert_eq!(pending.len(), 2);
    assert_eq!(vacancies.len(), 2);
    let db = Connection::open_with_flags(
        root.join("campaigns.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let mut expiries = Vec::new();
    for (name, posting) in [
        ("namesake", PANTA_SOURCED_CV_NAMESAKE),
        ("chosen", PANTA_SOURCED_CV_CHOSEN),
    ] {
        let publication = &seed[name];
        let anchor = &publication["anchor"];
        let retained: Vec<_> = pending
            .iter()
            .filter(|item| json!(item.id) == anchor["reference"]["pendingId"])
            .collect();
        let [retained] = retained.as_slice() else {
            panic!("expected the exact retained source");
        };
        let url = format!(
            "https://jobs.lever.co/fixture/{posting}?ref={}",
            retained.operation_id
        );
        assert_eq!(
            retained
                .lead
                .original_url(anchor["reference"]["sourceKey"].as_str().unwrap()),
            Some(url.clone())
        );
        assert_eq!(retained.lead.title, "Synthetic warehouse role");
        assert_eq!(json!(retained.observed_at), anchor["observedAt"]);
        let observed_at = time::OffsetDateTime::parse(&retained.observed_at, &Rfc3339)
            .unwrap()
            .unix_timestamp();
        assert!(observed_at >= started && observed_at <= campaign::now());
        let observation = &publication["observation"];
        assert_eq!(observation["sourceUrl"], url);
        assert_eq!(
            observation["apiUrl"],
            format!("https://api.lever.co/v0/postings/fixture/{posting}")
        );
        assert_eq!(
            observation["identity"],
            json!({"authority":"lever","tenant":"fixture","postingId":posting})
        );
        assert_eq!(observation["title"], "Synthetic warehouse role");
        let adopted: Vec<_> = vacancies
            .iter()
            .filter(|vacancy| json!(vacancy.vacancy_id) == publication["selection"]["vacancyId"])
            .collect();
        let [adopted] = adopted.as_slice() else {
            panic!("expected the exact adopted source");
        };
        assert_eq!(
            adopted.official_source.as_ref().unwrap().posting_id,
            posting
        );

        let record = |key| -> serde_json::Value {
            let raw: String = db
                .query_row(
                    "SELECT receipt FROM requests WHERE id=?1",
                    [publication[key].as_str().unwrap()],
                    |row| row.get(0),
                )
                .unwrap();
            serde_json::from_str(&raw).unwrap()
        };
        assert_eq!(
            record("contextAuthorizationId")["reviewId"],
            publication["contextReviewId"]
        );
        assert_eq!(record("intakeId")["anchor"], *anchor);
        assert_eq!(
            record("intakeId")["reviewId"],
            publication["intakeReviewId"]
        );
        assert_eq!(
            record("verificationId")["observation"]["identity"],
            observation["identity"]
        );
        assert_eq!(
            record("assessmentId")["reviewId"],
            publication["assessmentReviewId"]
        );
        assert_eq!(record("assessmentId")["assessment"]["status"], "eligible");
        assert_eq!(record("assessmentReviewId")["observation"], *observation);
        assert_eq!(
            record("adoptionId")["reviewId"],
            publication["adoptionReviewId"]
        );
        assert_eq!(record("adoptionId")["selection"], publication["selection"]);
        assert_eq!(
            record("adoptionId")["eligibility"]["observationRevision"],
            *observation
        );
        for (review, expiry) in [
            ("contextReviewId", "contextExpiresAt"),
            ("intakeReviewId", "intakeExpiresAt"),
            ("assessmentReviewId", "assessmentExpiresAt"),
            ("adoptionReviewId", "adoptionExpiresAt"),
        ] {
            assert_eq!(record(review)["input"]["expiresAt"], publication[expiry]);
            let expiry = publication[expiry].as_i64().unwrap();
            assert!(expiry > campaign::now() && expiry <= campaign::now() + 600);
            expiries.push(expiry);
        }
    }
    assert_eq!(
        seed["validUntil"].as_i64().unwrap(),
        *expiries.iter().min().unwrap()
    );
    for (table, count) in [
        ("requests", 18),
        ("campaigns", 0),
        ("reviews", 0),
        ("attempts", 0),
    ] {
        assert_eq!(
            db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            count
        );
    }
    drop(db);

    let mut namesake = binding.scope.context.clone();
    namesake.panta_context_id =
        Some(serde_json::from_value(seed["namesake"]["pantaContextId"].clone()).unwrap());
    namesake.assessment_id =
        serde_json::from_value(seed["namesake"]["assessmentId"].clone()).unwrap();
    namesake.selection = serde_json::from_value(seed["namesake"]["selection"].clone()).unwrap();
    assert!(
        read_draft(
            &root,
            ReadInput {
                context: namesake,
                draft_id: Some(binding.draft_id),
                review: None
            }
        )
        .unwrap()
        .is_none()
    );
    assert_eq!(json!(view.root), seed["root"]);
    assert_eq!(view.head.ordinal, 1);
    assert_eq!(view.head.operation, view.root);
    assert!(view.head.parent.is_none() && view.previous.is_none());
    assert_eq!(view.head.order, order_for(&view.review.draft));
    assert!(view.review.draft.authored_wording.is_none());
    assert_eq!(json!(view.review.content_digest), seed["rootContentDigest"]);
    assert_eq!(json!(view.review.draft.facts), seed["facts"]);
    assert_eq!(view.review.draft.facts.len(), 2);
    let confirmed_facts = ProfileFactStore::new(&root).list().unwrap();
    assert_eq!(confirmed_facts.len(), 2);
    for (fact, source) in view.review.draft.facts.iter().zip(SOURCED_CV_SOURCES) {
        assert_eq!(fact.source, source);
        assert_eq!(fact.kind, "employment");
        assert_eq!(
            fact.contribution,
            format!("{SOURCED_CV_SENTENCE}\n\n{SOURCED_CV_SENTENCE}")
        );
        assert!(confirmed_facts.contains(fact));
    }
    assert_ne!(view.head.order[0], view.head.order[1]);
    assert_eq!(material_counts(&root), (2, 1, 0));
    let materials = store(&root, false).unwrap().unwrap();
    assert_eq!(
        schema_version(&materials.db).unwrap(),
        (super::super::APP, 2, 7)
    );
    assert_eq!(
        materials
            .db
            .query_row("SELECT count(*) FROM cv_order_saves", [], |row| row
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop(materials);
    let reviews = Reviews::default();
    let letter: Operation = serde_json::from_value(seed["letter"]["operation"].clone()).unwrap();
    assert_eq!(
        json!(reviews.check(&root, &letter).unwrap().unwrap()),
        seed["letter"]["file"]
    );
    let source_stores = || {
        [
            "campaigns.sqlite3",
            "pending-panta-sources-v2.sqlite3",
            "goal-vacancies.sqlite3",
            "career-profile.sqlite3",
            "goals.sqlite3",
        ]
        .map(|file| fs::read(root.join(file)).unwrap())
    };
    let original_sources = source_stores();

    // Continue only in this test's own disposable copy after the producer has retired.
    let reverse = view.head.order.iter().rev().cloned().collect();
    let pending = stage(&root, request(&view, reverse)).unwrap();
    assert!(matches!(
        settle(&root, &pending).unwrap().outcome,
        SaveOutcome::Committed { .. }
    ));
    let second = reopen(&root, &view);
    assert_eq!(second.head.ordinal, 2);
    assert_eq!(second.review.draft.facts[1], view.review.draft.facts[0]);
    let proposed = "On 8 March 2024, I checked 12 deliveries.";
    let mut input = wording_input(&second, proposed);
    input.target.fact_id = view.head.order[0].id.clone();
    input.target.fact_revision = view.head.order[0].revision.clone();
    let wording = wording::review(&root, input).unwrap();
    let source = json!(wording.wording.source);
    assert_eq!(source["originalSourceLine"], 3);
    assert_eq!(source["fact"]["source"], SOURCED_CV_SOURCES[0]);
    assert_eq!(source["originalText"], SOURCED_CV_SENTENCE);
    wording::stage(&root, approved_wording(&wording)).unwrap();
    assert!(matches!(
        wording::commit(&root, wording_key(&wording))
            .unwrap()
            .outcome,
        wording::Outcome::Committed { .. }
    ));
    let third = reopen(&root, &view);
    assert_eq!(third.head.ordinal, 3);
    assert_eq!(third.head.parent.as_ref(), Some(&second.head.operation));
    assert_eq!(third.head.order, second.head.order);
    let file_input = export(&third);
    present_file(&reviews, &root, file_input.clone()).unwrap();
    assert_eq!(material_counts(&root), (4, 3, 0));
    let saved = save_file(&reviews, &root, file_input.clone()).unwrap();
    assert_eq!(saved.revision, third.head.operation);
    let reset = stage(&root, request(&third, view.head.order.clone())).unwrap();
    assert!(matches!(
        settle(&root, &reset).unwrap().outcome,
        SaveOutcome::Committed { .. }
    ));
    let fourth = reopen(&root, &view);
    assert_eq!(fourth.head.ordinal, 4);
    assert_eq!(fourth.head.parent.as_ref(), Some(&third.head.operation));
    assert_eq!(fourth.head.order, view.head.order);
    assert_eq!(material_counts(&root), (5, 4, 1));
    assert_eq!(fourth.review.draft.paragraphs[2].text, proposed);
    assert_eq!(fourth.review.draft.paragraphs[4].text, SOURCED_CV_SENTENCE);

    let history = super::super::recorded_review(&root, goal_id, saved.revision.operation_id)
        .unwrap()
        .unwrap();
    assert_eq!(history.document.as_ref(), Some(&saved.document));
    let anchor = HistoryAnchor {
        goal_id,
        review: history.operation,
    };
    let prior = historical_file::read_saved_cv(
        &root,
        SavedCvEntry::History {
            anchor: &anchor,
            document: history.document.as_ref().unwrap(),
        },
        true,
    )
    .unwrap();
    let receipt =
        historical_file::read_saved_cv(&root, SavedCvEntry::Receipt(&saved), true).unwrap();
    assert_eq!(prior.version.binding(), receipt.version.binding());
    assert_eq!(prior.adoption, receipt.adoption);
    let historical_file::HistoricalSelection::Panta(adoption) = &prior.adoption else {
        panic!("expected a retained Panta adoption");
    };
    assert_eq!(json!(adoption.id), seed["chosen"]["adoptionId"]);
    assert_eq!(
        prior.version.binding().file_version_id,
        saved.document.file_version_id
    );
    let bytes = prior.content.unwrap().bytes;
    assert_eq!(bytes, receipt.content.unwrap().bytes);
    assert_eq!(bytes, lookup_in_test(&root, &third.head.operation).bytes);
    assert_eq!(saved.document.byte_length as usize, bytes.len());
    let xml = authored_docx_body(&bytes);
    let text: Vec<_> = xml
        .split("<w:t xml:space=\"preserve\">")
        .skip(1)
        .map(|tail| tail.split_once("</w:t>").unwrap().0)
        .collect();
    assert_eq!(
        text,
        [
            third.review.draft.paragraphs[0].text.as_str(),
            SOURCED_CV_SENTENCE,
            SOURCED_CV_SENTENCE,
            SOURCED_CV_SENTENCE,
            proposed
        ]
    );

    save_fixture(&root, "file-input.json", &file_input);
    save_fixture(&root, "file-version.json", &saved.document.file_version_id);
    let stores = || {
        [
            "campaigns.sqlite3",
            "pending-panta-sources-v2.sqlite3",
            "goal-vacancies.sqlite3",
            "career-documents.sqlite3",
            "career-profile.sqlite3",
            "goals.sqlite3",
            super::super::FILE,
        ]
        .map(|file| fs::read(root.join(file)).unwrap())
    };
    let before = stores();
    succeeded(child(&root, "read-older-authored-file"));
    assert_eq!(stores(), before);
    assert_eq!(source_stores(), original_sources);
    assert_eq!(reopen(&root, &view).head, fourth.head);
    assert_eq!(
        json!(reviews.check(&root, &letter).unwrap().unwrap()),
        seed["letter"]["file"]
    );
}

#[test]
fn installed_panta_sourced_cv_seed_refuses_occupied_or_non_directory_roots() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let marker = root.join("existing");
    fs::write(&marker, b"synthetic existing file").unwrap();
    for path in [&root, &marker] {
        let output = child(path, PANTA_SOURCED_CV_SEED_ACTION);
        assert!(!output.status.success());
        assert!(!String::from_utf8_lossy(&output.stdout).contains(PANTA_SOURCED_CV_SEED_SCHEMA));
    }
    assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
    assert_eq!(fs::read(&marker).unwrap(), b"synthetic existing file");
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
fn interrupted_upgrade_rolls_back_the_copy_and_then_the_original() {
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
        let rolled_back = fs::read(repaired.join(leaf)).unwrap();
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
        // Opening the original ends the stopped save exactly as on the copy.
        assert_eq!(prior_rows(root), rows);
        assert!(!root.join(&journal).exists());
        assert_eq!(fs::read(root.join(leaf)).unwrap(), rolled_back);
    });
}

#[test]
fn authored_cv_binds_duplicate_occurrence_and_frozen_docx_to_its_root() {
    tauri::async_runtime::block_on(async {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        let original = "I checked 12 deliveries on 8 March 2024.";
        let contribution = format!("{original}\n\n{original}");
        let proposed = " On 8 March 2024, I checked 12 deliveries. 𐀀e\u{301} ";
        let goal_id = goal(root);
        let adoption = draft_order_fixture::assessment_only(root, goal_id, "42").await;
        let facts = vec![fact(root, &contribution), fact(root, &contribution)];
        let reviews = Reviews::default();
        let baseline = reviews
            .review(root, material(&adoption, Kind::Cv, facts.clone()))
            .unwrap();
        let letter = reviews
            .review(root, material(&adoption, Kind::Letter, facts))
            .unwrap();
        let view = selected(root, &baseline);
        let historical = lookup_in_test(root, &baseline.operation);
        assert!(historical.draft.authored_wording.is_none());
        let serialized = serde_json::to_string(&historical.draft).unwrap();
        assert!(!serialized.contains("authoredWording"));
        assert_eq!(
            serde_json::to_string(&serde_json::from_str::<Draft>(&serialized).unwrap()).unwrap(),
            serialized
        );
        let legacy_letter = lookup_in_test(root, &letter.operation);
        assert!(legacy_letter.draft.authored_wording.is_none());
        assert_eq!(legacy_letter.draft.request.kind, Kind::Letter);

        let a = &historical.draft.facts[0];
        let b = &historical.draft.facts[1];
        assert_ne!(a.id, b.id);
        let wording = super::super::cv_wording::one_paragraph_fixture(
            view.binding.draft_id,
            view.root.clone(),
            a,
            2,
            proposed.into(),
        );
        let mut candidate = historical.draft.clone();
        candidate.request.operation_id = Some(Uuid::new_v4());
        let authored = wording.apply(candidate.clone()).unwrap();
        let expected = [
            historical.draft.paragraphs[0].text.as_str(),
            original,
            proposed,
            original,
            original,
        ];
        assert_eq!(
            authored
                .paragraphs
                .iter()
                .map(|p| p.text.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        assert!(wording.apply(legacy_letter.draft).is_err());
        let mut graft = candidate.clone();
        graft.facts[0].revision = b.revision.clone();
        assert!(wording.apply(graft).is_err());
        let mut changed_source = candidate.clone();
        changed_source.facts[0]
            .source
            .push_str(" substituted source label");
        assert!(wording.apply(changed_source).is_err());
        let mut malformed = serde_json::to_value(&authored).unwrap();
        malformed["authoredWording"]["version"] = json!("2");
        assert!(serde_json::from_value::<Draft>(malformed).is_err());
        let mut duplicate = serde_json::to_value(&wording).unwrap();
        let same_edit = duplicate["edits"][0].clone();
        duplicate["edits"].as_array_mut().unwrap().push(same_edit);
        let duplicate: super::super::cv_wording::AuthoredWording =
            serde_json::from_value(duplicate).unwrap();
        assert!(duplicate.apply(candidate.clone()).is_err());
        let mut explicit_null = serde_json::to_value(&candidate).unwrap();
        explicit_null["authoredWording"] = serde_json::Value::Null;
        assert!(serde_json::from_value::<Draft>(explicit_null).is_err());

        let regular = PreparedRevision::new(authored.clone(), &view.head).unwrap();
        let authored_operation = regular.revision.operation.clone();
        write(root, |db| {
            let draft = RetainedDraft::exact(db, &view.binding.scope, view.binding.draft_id)?;
            regular.append(db, &draft)
        })
        .unwrap();
        let accepted = lookup_in_test(root, &authored_operation);
        assert_eq!(accepted.draft, authored);
        let document = authored_docx_body(&accepted.bytes);
        let decoded = document
            .split("<w:t xml:space=\"preserve\">")
            .skip(1)
            .map(|tail| tail.split_once("</w:t>").unwrap().0)
            .collect::<Vec<_>>();
        assert_eq!(decoded, expected);
        assert_eq!(material_counts(root).2, 0);
        assert_eq!(lookup_in_test(root, &view.root).bytes, historical.bytes);

        let active = reopen(root, &view);
        let mut moved_order = active.head.order.clone();
        moved_order.reverse();
        let moved = stage(root, request(&active, moved_order)).unwrap();
        assert!(matches!(
            settle(root, &moved).unwrap().outcome,
            SaveOutcome::Committed { .. }
        ));
        let incoming = reopen(root, &view);
        assert_eq!(incoming.review.draft.facts[0].id, b.id);
        assert_eq!(incoming.review.draft.paragraphs[4].text, proposed);
        assert_eq!(
            incoming.review.draft.authored_wording.as_ref(),
            Some(&wording)
        );
        let mut restore = request(&incoming, view.head.order.clone());
        restore.intent = OrderIntent::Restore {
            revision: authored_operation.clone(),
        };
        let restore = stage(root, restore).unwrap();
        assert!(matches!(
            settle(root, &restore).unwrap().outcome,
            SaveOutcome::Committed { .. }
        ));
        let restored = reopen(root, &view);
        assert_eq!(restored.review.draft.paragraphs[2].text, proposed);

        let mut wrong_delta = restored.review.draft.clone();
        wrong_delta.request.operation_id = Some(Uuid::new_v4());
        wrong_delta.paragraphs[3].text = "Unreviewed change".into();
        assert_invalid_authored_head(
            root,
            &restored,
            PreparedRevision::new(wrong_delta, &restored.head).unwrap(),
        );

        let mut wrong_file = restored.review.draft.clone();
        wrong_file.request.operation_id = Some(Uuid::new_v4());
        let mut resealed = PreparedRevision::new(wrong_file.clone(), &restored.head).unwrap();
        resealed.bytes.clone_from(&historical.bytes);
        resealed.content_digest.clone_from(&historical.digest);
        resealed.revision.operation.review_digest =
            key(&(&wrong_file, &resealed.content_digest)).unwrap();
        assert_invalid_authored_head(root, &restored, resealed);

        let mut other_root = restored.review.draft.clone();
        other_root.request.operation_id = Some(Uuid::new_v4());
        other_root.authored_wording = None;
        other_root
            .paragraphs
            .clone_from(&historical.draft.paragraphs);
        let other = super::super::cv_wording::one_paragraph_fixture(
            view.binding.draft_id,
            letter.operation,
            a,
            2,
            proposed.into(),
        )
        .apply(other_root)
        .unwrap();
        assert_invalid_authored_head(
            root,
            &restored,
            PreparedRevision::new(other, &restored.head).unwrap(),
        );
        assert_eq!(reopen(root, &view).head.operation, restored.head.operation);

        let restore_words = super::super::cv_wording::one_paragraph_fixture(
            view.binding.draft_id,
            view.root.clone(),
            a,
            2,
            original.to_owned(),
        );
        candidate.request.operation_id = Some(Uuid::new_v4());
        let restored_words = restore_words.apply(candidate).unwrap();
        let restored_words = PreparedRevision::new(restored_words, &restored.head).unwrap();
        let restored_words = write(root, |db| {
            let draft = RetainedDraft::exact(db, &view.binding.scope, view.binding.draft_id)?;
            restored_words.append(db, &draft)
        })
        .unwrap();
        let same_bytes = lookup_in_test(root, &restored_words.operation);
        assert_eq!(same_bytes.bytes, historical.bytes);
        assert_eq!(
            same_bytes.draft.authored_wording.as_ref(),
            Some(&restore_words)
        );
        assert_ne!(
            restored_words.operation.review_digest,
            view.root.review_digest
        );
        assert_eq!(material_counts(root).2, 0);
    });
}

fn lookup_in_test(root: &Path, operation: &Operation) -> Stored {
    read(root, |db| lookup_in(db, operation))
        .unwrap()
        .flatten()
        .unwrap()
}

fn authored_docx_body(bytes: &[u8]) -> String {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut document = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut document)
        .unwrap();
    document
}

fn assert_invalid_authored_head(root: &Path, parent: &DraftView, invalid: PreparedRevision) {
    // Roll back the deliberately inconsistent record after a direct read of its fully resealed row.
    let result = write::<()>(root, |db| {
        let draft = RetainedDraft::exact(db, &parent.binding.scope, parent.binding.draft_id)?;
        let revision = invalid.append(db, &draft)?;
        assert!(lookup_in(db, &revision.operation).is_err());
        Err(Error::ReviewUnavailable)
    });
    assert!(matches!(result, Err(Error::ReviewUnavailable)));
}

fn wording_input(view: &DraftView, text: &str) -> wording::ReviewInput {
    let fact = &view.review.draft.facts[0];
    wording::ReviewInput {
        binding: view.binding.clone(),
        request_id: Uuid::new_v4(),
        parent: view.head.operation.clone(),
        target: super::super::cv_wording::ParagraphAnchor {
            fact_id: fact.id.clone(),
            fact_revision: fact.revision.clone(),
            emitted_ordinal: 2,
        },
        proposed: text.into(),
    }
}

fn approved_wording(review: &wording::Review) -> wording::StageInput {
    wording::StageInput {
        request: review.wording.request.clone(),
        review_digest: review.review_digest.clone(),
        accuracy_confirmed: true,
    }
}

fn wording_key(review: &wording::Review) -> wording::ReceiptInput {
    wording::ReceiptInput {
        binding: review.wording.request.binding.clone(),
        request_id: review.wording.request.request_id,
        review_digest: review.review_digest.clone(),
    }
}

#[test]
fn staged_wording_and_order_each_win_once_against_the_same_saved_parent() {
    tauri::async_runtime::block_on(async {
        let original = "Checked the deliveries.";
        let proposal = "Checked the deliveries before dispatch.";
        let second = "Recorded the warehouse counts.";
        for wording_first in [true, false] {
            let temporary = tempfile::tempdir().unwrap();
            let root = temporary.path();
            let adoption = draft_order_fixture::assessment_only(root, goal(root), "42").await;
            let first_fact = fact(root, &format!("{original}\n\n{original}"));
            let other_fact = fact(root, second);
            let baseline = Reviews::default()
                .review(
                    root,
                    material(&adoption, Kind::Cv, vec![first_fact, other_fact]),
                )
                .unwrap();
            let view = selected(root, &baseline);
            let original_bytes = lookup_in_test(root, &view.head.operation).bytes;
            let original_counts = material_counts(root);
            let materials = root.join(super::super::FILE);
            let reverse: Vec<_> = view.head.order.iter().rev().cloned().collect();
            let order = stage(root, request(&view, reverse.clone())).unwrap();
            let with_order_only = fs::read(&materials).unwrap();
            let mut collision = wording_input(&view, proposal);
            collision.request_id = order.request.request_id;
            let collision = wording::review(root, collision).unwrap();
            assert!(matches!(
                wording::stage(root, approved_wording(&collision)),
                Err(Error::RequestConflict)
            ));
            assert_eq!(observe(root, &order, None).save, Some(order.clone()));
            assert_eq!(fs::read(&materials).unwrap(), with_order_only);

            let reviewed = wording::review(root, wording_input(&view, proposal)).unwrap();
            let key = wording_key(&reviewed);
            let duplicate = if wording_first {
                None
            } else {
                save_fixture(
                    root,
                    "wording-stage.json",
                    &serde_json::json!({
                        "request": &reviewed.wording.request,
                        "reviewDigest": &reviewed.review_digest,
                        "accuracyConfirmed": true,
                    }),
                );
                Some(PausedChild::start(
                    root,
                    "repeat-wording-admission",
                    "wording-stage-after-absent",
                ))
            };
            let wording = wording::stage(root, approved_wording(&reviewed)).unwrap();
            assert_ne!(wording.wording.request.request_id, order.request.request_id);
            assert_eq!(wording.wording.request.parent, order.request.parent);
            assert_eq!(wording.outcome, wording::Outcome::Pending);
            assert_eq!(order.outcome, SaveOutcome::Pending);
            assert_eq!(material_counts(root), original_counts);

            let (winner, expected_order, expected_text) = if wording_first {
                let receipt = wording::commit(root, key.clone()).unwrap();
                let wording::Outcome::Committed { revision } = &receipt.outcome else {
                    panic!("original wording did not settle");
                };
                let winner = revision.clone();
                let unchanged = fs::read(&materials).unwrap();
                assert!(matches!(settle(root, &order), Err(Error::StaleParent)));
                assert_eq!(observe(root, &order, None).save, Some(order.clone()));
                assert_eq!(wording::commit(root, key.clone()).unwrap(), receipt);
                assert_eq!(fs::read(&materials).unwrap(), unchanged);
                (
                    winner,
                    view.head.order.clone(),
                    [original, proposal, second],
                )
            } else {
                let receipt = settle(root, &order).unwrap();
                let SaveOutcome::Committed { revision } = &receipt.outcome else {
                    panic!("original section order did not settle");
                };
                let winner = revision.operation.clone();
                let unchanged = fs::read(&materials).unwrap();
                save_fixture(root, "wording-expected-replay.json", &wording);
                duplicate.unwrap().release();
                assert_eq!(wording::check(root, &key).unwrap(), Some(wording));
                assert!(matches!(
                    wording::commit(root, key),
                    Err(Error::StaleParent)
                ));
                assert_eq!(settle(root, &order).unwrap(), receipt);
                assert_eq!(fs::read(&materials).unwrap(), unchanged);
                (winner, reverse, [second, original, original])
            };
            let current = reopen(root, &view);
            assert_eq!(current.head.operation, winner);
            assert_eq!(current.head.parent, Some(view.head.operation.clone()));
            assert_eq!(current.head.order, expected_order);
            assert_eq!(
                current
                    .review
                    .draft
                    .paragraphs
                    .iter()
                    .skip(1)
                    .map(|p| p.text.as_str())
                    .collect::<Vec<_>>(),
                expected_text,
            );
            assert_docx_order(root, &current.review, &expected_text);
            assert_eq!(
                lookup_in_test(root, &view.head.operation).bytes,
                original_bytes
            );
            assert_eq!(
                material_counts(root),
                (
                    original_counts.0 + 1,
                    original_counts.1 + 1,
                    original_counts.2
                )
            );
            assert!(!root.join("career-documents.sqlite3").exists());
        }
    });
}

#[test]
fn exact_wording_settlement_survives_source_loss_and_rejects_contradictory_pending() {
    tauri::async_runtime::block_on(async {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path();
        let adoption = draft_order_fixture::assessment_only(root, goal(root), "42").await;
        let confirmed = fact(root, "Checked the deliveries.\n\nChecked the deliveries.");
        let baseline = Reviews::default()
            .review(root, material(&adoption, Kind::Cv, vec![confirmed]))
            .unwrap();
        let view = selected(root, &baseline);
        let reviewed = wording::review(
            root,
            wording_input(&view, "Checked deliveries before dispatch."),
        )
        .unwrap();
        let receipt_key = wording_key(&reviewed);
        wording::stage(root, approved_wording(&reviewed)).unwrap();
        save_fixture(root, "wording-commit.json", &receipt_key);
        let waiting = PausedChild::start(
            root,
            "repeat-wording-settlement",
            "wording-before-current-source",
        );
        let committed = wording::commit(root, receipt_key.clone()).unwrap();
        assert!(matches!(
            committed.outcome,
            wording::Outcome::Committed { .. }
        ));
        save_fixture(root, "wording-expected-replay.json", &committed);
        fs::rename(
            root.join("goal-vacancies.sqlite3"),
            root.join("held-vacancies.sqlite3"),
        )
        .unwrap();
        let materials = root.join(super::super::FILE);
        let settled_bytes = fs::read(&materials).unwrap();
        waiting.release();
        assert_eq!(wording::check(root, &receipt_key).unwrap(), Some(committed));
        assert_eq!(fs::read(&materials).unwrap(), settled_bytes);

        let original_bytes = lookup_in_test(root, &view.head.operation).bytes;
        let successor_bytes = lookup_in_test(root, &reviewed.wording.candidate).bytes;
        let count = material_counts(root);
        write(root, |db| {
            let changed = db
                .execute(
                    "UPDATE cv_wording_saves SET outcome=?1 WHERE request=?2",
                    params![
                        encode(&wording::Outcome::Pending)?,
                        receipt_key.request_id.to_string(),
                    ],
                )
                .map_err(|_| Error::StoreUnavailable)?;
            assert_eq!(changed, 1);
            Ok(())
        })
        .unwrap();
        let contradictory_bytes = fs::read(&materials).unwrap();
        assert!(matches!(
            wording::check(root, &receipt_key),
            Err(Error::StoreUnavailable)
        ));
        assert!(matches!(
            wording::stage(root, approved_wording(&reviewed)),
            Err(Error::StoreUnavailable)
        ));
        assert!(matches!(
            wording::commit(root, receipt_key),
            Err(Error::StoreUnavailable)
        ));
        assert_eq!(fs::read(&materials).unwrap(), contradictory_bytes);
        assert_eq!(
            lookup_in_test(root, &view.head.operation).bytes,
            original_bytes
        );
        assert_eq!(
            lookup_in_test(root, &reviewed.wording.candidate).bytes,
            successor_bytes
        );
        assert_eq!(material_counts(root), count);
        assert!(!root.join("goal-vacancies.sqlite3").exists());
        assert!(!root.join("career-documents.sqlite3").exists());
    });
}

#[test]
fn wording_stage_parent_comparison_and_exact_passive_recovery() {
    tauri::async_runtime::block_on(async {
        for first in [0, 1] {
            let temporary = tempfile::tempdir().unwrap();
            let root = temporary.path();
            let original = "Checked the deliveries.";
            let contribution = format!("{original}\n\n{original}");
            let adoption = draft_order_fixture::assessment_only(root, goal(root), "42").await;
            let source = fact(root, &contribution);
            let reviews = Reviews::default();
            let baseline = reviews
                .review(root, material(&adoption, Kind::Cv, vec![source.clone()]))
                .unwrap();
            let view = selected(root, &baseline);
            let materials = root.join(super::super::FILE);
            let unchanged = fs::read(&materials).unwrap();
            assert!(matches!(
                wording::review(root, wording_input(&view, original)),
                Err(Error::InvalidRequest)
            ));
            assert_eq!(fs::read(&materials).unwrap(), unchanged);
            read(root, |db| {
                assert_eq!(schema_version(db)?.1, 2);
                Ok(())
            })
            .unwrap();

            let proposed = "  Checked the deliveries in spring. 𐀀e\u{301} ";
            let stage_a = wording::review(root, wording_input(&view, proposed)).unwrap();
            let stage_b = wording::review(root, wording_input(&view, proposed)).unwrap();
            assert_ne!(stage_a.wording.candidate, stage_b.wording.candidate);
            assert_eq!(
                stage_a.wording.content_digest,
                stage_b.wording.content_digest
            );
            let reviewed = [stage_a, stage_b];
            assert_eq!(fs::read(&materials).unwrap(), unchanged);
            let mut denied = approved_wording(&reviewed[0]);
            denied.accuracy_confirmed = false;
            assert!(matches!(
                wording::stage(root, denied),
                Err(Error::InvalidRequest)
            ));
            assert_eq!(fs::read(&materials).unwrap(), unchanged);
            for item in &reviewed {
                let staged = wording::stage(root, approved_wording(item)).unwrap();
                assert_eq!(staged.outcome, wording::Outcome::Pending);
                assert_eq!(
                    wording::check(root, &wording_key(item)).unwrap(),
                    Some(staged)
                );
            }
            assert_eq!(reopen(root, &view).head.operation, view.head.operation);
            assert_eq!(material_counts(root).2, 0);
            let mut cross_kind = request(&view, view.head.order.clone());
            cross_kind.request_id = reviewed[0].wording.request.request_id;
            assert!(matches!(
                stage(root, cross_kind),
                Err(Error::RequestConflict)
            ));

            let admitted_latest = wording::latest(root, view.binding.clone())
                .unwrap()
                .unwrap();
            assert_eq!(admitted_latest.wording.request, reviewed[1].wording.request);
            assert_eq!(admitted_latest.outcome, wording::Outcome::Pending);
            let winner = &reviewed[first];
            let loser = &reviewed[1 - first];
            let settled = wording::commit(root, wording_key(winner)).unwrap();
            assert_eq!(
                settled.outcome,
                wording::Outcome::Committed {
                    revision: winner.wording.candidate.clone()
                }
            );
            assert!(matches!(
                wording::commit(root, wording_key(loser)),
                Err(Error::StaleParent)
            ));
            assert_eq!(
                wording::check(root, &wording_key(loser))
                    .unwrap()
                    .unwrap()
                    .outcome,
                wording::Outcome::Pending
            );
            let later = reopen(root, &view);
            assert_eq!(
                later.review.draft.paragraphs[2].text,
                winner.wording.request.proposed
            );
            assert_eq!(later.review.draft.paragraphs[1].text, original);
            let before = fs::read(&materials).unwrap();
            let stale_same = wording_input(&view, &winner.wording.request.proposed);
            assert!(matches!(
                wording::review(root, stale_same),
                Err(Error::StaleParent)
            ));
            let current_same = wording_input(&later, &winner.wording.request.proposed);
            assert!(matches!(
                wording::review(root, current_same),
                Err(Error::InvalidRequest)
            ));
            assert_eq!(fs::read(&materials).unwrap(), before);
            let mut changed_replay = approved_wording(winner);
            changed_replay.request.proposed.push('!');
            assert!(matches!(
                wording::stage(root, changed_replay),
                Err(Error::RequestConflict)
            ));
            assert_eq!(
                wording::stage(root, approved_wording(winner)).unwrap(),
                settled
            );

            let other = wording::review(
                root,
                wording_input(&later, "Counted test deliveries before dispatch."),
            )
            .unwrap();
            wording::stage(root, approved_wording(&other)).unwrap();
            let ignored_ack = wording_key(&other);
            fs::write(
                root.join("wording-request.json"),
                serde_json::to_vec(&ignored_ack).unwrap(),
            )
            .unwrap();
            let actor = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "campaign_materials::draft_order::tests::wording_receipt_subprocess",
                ])
                .env("KAREERO_WORDING_TEST_ROOT", root)
                .env("KAREERO_WORDING_TEST_ACTION", "commit")
                .output()
                .unwrap();
            assert_eq!(actor.status.code(), Some(19), "{actor:?}");
            assert!(
                actor.stdout.is_empty()
                    || !String::from_utf8_lossy(&actor.stdout).contains("Wording receipt")
            );
            assert_eq!(reopen(root, &view).head.operation, other.wording.candidate);
            let before_generic_save = fs::read(&materials).unwrap();
            let counts_before_generic_save = material_counts(root);
            let generic_error = match reviews.save(root, &winner.wording.candidate) {
                Err(error) => error,
                Ok(_) => panic!("an authored review must not enter the generic import"),
            };
            assert_eq!(generic_error, Error::DraftOwnsReview);
            assert!(!lookup_in_test(root, &winner.wording.candidate).save_attempted);
            assert_eq!(material_counts(root), counts_before_generic_save);
            assert_eq!(fs::read(&materials).unwrap(), before_generic_save);
            println!("Generic Save refused before claim: {generic_error:?}");
            assert!(matches!(
                read(root, |db| require_legacy_file_claim(
                    db,
                    &winner.wording.candidate
                )),
                Err(Error::DraftOwnsReview)
            ));

            let legacy = reviews
                .review(root, material(&adoption, Kind::Letter, vec![source]))
                .unwrap();
            reviews.present(root, &legacy.operation).unwrap();
            assert!(reviews.save(root, &legacy.operation).is_ok());

            let claims = material_counts(root).2;
            fs::rename(
                root.join("goal-vacancies.sqlite3"),
                root.join("held-vacancies.sqlite3"),
            )
            .unwrap();
            let before_cold = fs::read(&materials).unwrap();
            let cold = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "campaign_materials::draft_order::tests::wording_receipt_subprocess",
                    "--nocapture",
                ])
                .env("KAREERO_WORDING_TEST_ROOT", root)
                .env("KAREERO_WORDING_TEST_ACTION", "check")
                .output()
                .unwrap();
            assert!(cold.status.success(), "{cold:?}");
            assert!(String::from_utf8_lossy(&cold.stdout).contains("Wording receipt"));
            assert_eq!(
                wording::check(root, &wording_key(winner)).unwrap(),
                Some(settled.clone())
            );
            assert_eq!(wording::commit(root, wording_key(winner)).unwrap(), settled);
            let latest = wording::latest(root, view.binding.clone())
                .unwrap()
                .unwrap();
            assert_eq!(latest.wording.request, other.wording.request);
            assert_eq!(
                latest.outcome,
                wording::Outcome::Committed {
                    revision: other.wording.candidate.clone()
                }
            );
            let mut foreign = view.binding.clone();
            foreign.draft_id = Uuid::new_v4();
            assert!(wording::latest(root, foreign).is_err());
            assert_eq!(fs::read(&materials).unwrap(), before_cold);
            assert_eq!(material_counts(root).2, claims);
            assert!(!root.join("goal-vacancies.sqlite3").exists());

            let reject_missing = write::<()>(root, |db| {
                let exact = winner.wording.candidate.clone();
                let mut stored = lookup_in(db, &exact)?.ok_or(Error::StoreUnavailable)?;
                stored.draft.authored_wording = None;
                let digest = key(&(&stored.draft, &stored.digest))?;
                let (_, mut revision) =
                    revision_in(db, exact.operation_id)?.ok_or(Error::StoreUnavailable)?;
                revision.operation.review_digest = digest.clone();
                db.execute("UPDATE material_reviews SET record=?1,review_digest=?2,draft_digest=?3 WHERE operation=?4",
                    params![encode(&stored.draft)?, digest, key(&stored.draft)?, exact.operation_id.to_string()])
                    .map_err(|_| Error::StoreUnavailable)?;
                db.execute(
                    "UPDATE cv_draft_revisions SET record=?1 WHERE operation=?2",
                    params![encode(&revision)?, exact.operation_id.to_string()],
                )
                .map_err(|_| Error::StoreUnavailable)?;
                assert!(lookup_in(db, &revision.operation).is_err());
                Err(Error::ReviewUnavailable)
            });
            assert!(matches!(reject_missing, Err(Error::ReviewUnavailable)));
            assert_eq!(fs::read(&materials).unwrap(), before_cold);
        }
    });
}

#[test]
fn wording_receipt_subprocess() {
    let Some(root) = std::env::var_os("KAREERO_WORDING_TEST_ROOT") else {
        return;
    };
    let root = std::path::PathBuf::from(root);
    let request: wording::ReceiptInput =
        serde_json::from_slice(&fs::read(root.join("wording-request.json")).unwrap()).unwrap();
    if std::env::var("KAREERO_WORDING_TEST_ACTION").as_deref() == Ok("commit") {
        assert!(matches!(
            wording::commit(&root, request).unwrap().outcome,
            wording::Outcome::Committed { .. }
        ));
        std::process::exit(19);
    }
    let outcome = wording::check(&root, &request).unwrap().unwrap();
    assert!(matches!(
        outcome.outcome,
        wording::Outcome::Committed { .. }
    ));
    println!("Wording receipt retained");
}

fn append_authored_paragraph(root: &Path, view: &DraftView, text: &str) -> DraftView {
    let review = wording::review(root, wording_input(view, text)).unwrap();
    wording::stage(root, approved_wording(&review)).unwrap();
    wording::commit(root, wording_key(&review)).unwrap();
    let next = reopen(root, view);
    assert_eq!(next.head.operation, review.wording.candidate);
    next
}

const COMPLETED_WORD_SAVE: &str = "Completed Word save without forwarding its reply";
const CHECKED_COMPLETED_WORD_SAVE: &str = "Checked the original completed Word save";

fn completed_word_child(root: &Path, action: &str, marker: &str) {
    let output = subprocess(root, action)
        .env_remove(CHILD_BARRIER)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "Word save test actor failed: {action}"
    );
    assert!(output.stdout.len() <= 4096);
    let status = std::str::from_utf8(&output.stdout).unwrap();
    assert_eq!(status.lines().filter(|line| *line == marker).count(), 1);
    assert!(status.contains("1 passed"));
}

fn check_completed_word_save(root: &Path, input: ExportInput) {
    use crate::career_documents::{
        DocumentMember, DocumentOrigin, DocumentStore, ListedDocumentOrigin,
    };
    use sha2::{Digest, Sha256};

    let frozen = lookup_in_test(root, &input.revision);
    let draft = read_draft(
        root,
        ReadInput {
            context: input.scope.context.clone(),
            draft_id: Some(input.draft_id),
            review: None,
        },
    )
    .unwrap()
    .unwrap();
    let goal = Uuid::parse_str(&input.scope.context.selection.goal_id).unwrap();
    let recorded = super::super::recorded_review(root, goal, input.revision.operation_id)
        .unwrap()
        .unwrap();
    assert_eq!(draft.binding, input.binding());
    assert_eq!(draft.head.operation, input.revision);
    assert_eq!(draft.head.order, order_for(&frozen.draft));
    assert_eq!(draft.review.operation, input.revision);
    assert_eq!(recorded.operation, input.revision);
    for review in [&draft.review, &recorded] {
        assert!(matches!(review.state, super::super::State::Saved));
        assert_eq!(review.draft, frozen.draft);
        assert_eq!(review.content_digest, frozen.digest);
    }

    let checked = check_file(root, input.clone()).unwrap();
    assert_eq!(checked.binding, input.binding());
    assert_eq!(checked.revision, input.revision);
    assert!(
        matches!(checked.origin, Some(FileOrigin::Generated { review }) if review == input.revision)
    );
    let document = checked.document.unwrap();
    assert_eq!(draft.review.document.as_ref(), Some(&document));
    assert_eq!(recorded.document.as_ref(), Some(&document));
    assert_eq!(document.filename, super::super::filename(&Kind::Cv));
    assert_eq!(document.format, "docx");
    assert_eq!(document.interpretation, "document");
    assert_eq!(document.content_digest, frozen.digest);
    assert_eq!(document.byte_length as usize, frozen.bytes.len());
    assert!(document.parent_version_id.is_none() && document.duplicate_of.is_none());

    let operation = input.revision.operation_id.to_string();
    let origin = DocumentOrigin::Generated {
        review_operation: operation.clone(),
        review_digest: input.revision.review_digest,
    };
    let store = DocumentStore::new(root);
    let listing = store.list_documents(None).unwrap();
    assert!(listing.next_before.is_none());
    let [only] = listing.documents.as_slice() else {
        panic!("expected exactly one generated document");
    };
    assert_eq!(only.document, document);
    assert!(matches!(only.origin, ListedDocumentOrigin::Generated));
    assert_eq!(
        store
            .document_operation(&document.file_version_id, &document.content_digest)
            .unwrap(),
        (operation, origin.clone())
    );
    let members = store
        .read_verified_members(&[DocumentMember {
            file_version_id: document.file_version_id,
            filename: document.filename,
            content_digest: document.content_digest,
        }])
        .unwrap();
    let [member] = members.as_slice() else {
        panic!("expected exactly one verified Word member");
    };
    assert!(member.bytes == frozen.bytes, "verified Word bytes changed");
    assert_eq!(
        format!("{:x}", Sha256::digest(&member.bytes)),
        frozen.digest
    );
    assert_eq!(member.origin, origin);
}

fn word_save_snapshot(
    root: &Path,
) -> std::collections::BTreeMap<std::path::PathBuf, Option<Vec<u8>>> {
    fn collect(
        root: &Path,
        directory: &Path,
        state: &mut std::collections::BTreeMap<std::path::PathBuf, Option<Vec<u8>>>,
    ) {
        for entry in fs::read_dir(directory).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            let name = entry.path();
            let relative = name.strip_prefix(root).unwrap().to_owned();
            let data = if kind.is_dir() {
                collect(root, &name, state);
                None
            } else {
                assert!(kind.is_file(), "unexpected Word fixture entry");
                Some(fs::read(&name).unwrap())
            };
            assert!(state.insert(relative, data).is_none());
        }
    }

    let mut state = std::collections::BTreeMap::new();
    collect(root, root, &mut state);
    state
}

#[test]
fn completed_word_save_survives_discarded_reply_on_all_original_drafts() {
    const AUTHORED: &str = "Verified the twelve-box total twice.";
    const PLAIN: &str = "Recorded a twelve-box total.";
    const SHARED: &str = "Logged the shared count.";
    const OTHER: &str = "Checked the north shelf.";
    const FIRST_SOURCE: &str = "Synthetic receiving log";
    const SECOND_SOURCE: &str = "Synthetic shelf log";

    tauri::async_runtime::block_on(async {
        for retained_panta in [false, true] {
            for authored in [false, true] {
                let directory = tempfile::tempdir().unwrap();
                let root = directory.path();
                let goal = goal(root);
                let adoption = if retained_panta {
                    draft_order_fixture::retained_panta(root, goal).await
                } else {
                    draft_order_fixture::current_campaign(root, goal, "42").await
                };
                let original = Reviews::default()
                    .review(
                        root,
                        material(
                            &adoption,
                            Kind::Cv,
                            vec![
                                fact_with_source(root, &format!("{SHARED}\n{PLAIN}"), FIRST_SOURCE),
                                fact_with_source(
                                    root,
                                    &format!("{SHARED}\n{OTHER}"),
                                    SECOND_SOURCE,
                                ),
                            ],
                        ),
                    )
                    .unwrap();
                let mut view = selected(root, &original);
                if authored {
                    view = append_authored_paragraph(root, &view, AUTHORED);
                }
                let input = export(&view);
                save_fixture(root, "file-input.json", &input);
                let expected = lookup_in_test(root, &input.revision);
                assert!(!expected.save_attempted);
                assert_eq!(view.head.order, order_for(&expected.draft));
                assert_eq!(expected.draft.facts[0].source, FIRST_SOURCE);
                assert_eq!(expected.draft.facts[1].source, SECOND_SOURCE);
                assert_eq!(expected.draft.source, original.draft.source);
                assert_eq!(expected.draft.authored_wording.is_some(), authored);
                let included = if authored { AUTHORED } else { PLAIN };
                let excluded = if authored { PLAIN } else { AUTHORED };
                assert_docx_order(root, &view.review, &[SHARED, included, SHARED, OTHER]);
                assert!(!authored_docx_body(&expected.bytes).contains(excluded));

                let before_counts = material_counts(root);
                let expected_revisions = 1 + i64::from(authored);
                assert_eq!(before_counts, (expected_revisions, expected_revisions, 0));
                assert!(!root.join(crate::career_documents::FILE).exists());
                let mut before_save = word_save_snapshot(root);
                completed_word_child(
                    root,
                    "complete-word-save-without-reply",
                    COMPLETED_WORD_SAVE,
                );

                let after_save = word_save_snapshot(root);
                let mut unchanged = after_save.clone();
                assert!(
                    unchanged
                        .remove(Path::new(crate::career_documents::FILE))
                        .is_some()
                );
                let claimed = unchanged.remove(Path::new(super::super::FILE)).unwrap();
                assert!(
                    before_save.remove(Path::new(super::super::FILE)).unwrap() != claimed,
                    "claim was not persisted"
                );
                assert!(
                    unchanged == before_save,
                    "Save changed an unrelated fixture record"
                );
                assert_eq!(material_counts(root), (before_counts.0, before_counts.1, 1));
                let retained = lookup_in_test(root, &input.revision);
                assert!(retained.save_attempted);
                assert!(
                    retained.bytes == expected.bytes,
                    "frozen Word bytes changed on Save"
                );
                assert_eq!(retained.digest, expected.digest);
                assert!(
                    retained.draft == expected.draft,
                    "Save changed frozen draft or source evidence"
                );

                completed_word_child(
                    root,
                    "check-completed-word-save",
                    CHECKED_COMPLETED_WORD_SAVE,
                );
                assert!(
                    word_save_snapshot(root) == after_save,
                    "cold Check changed persisted state"
                );
                assert_eq!(material_counts(root), (before_counts.0, before_counts.1, 1));
            }
        }
    });
}

#[test]
fn authored_file_claim_and_head_preserve_both_native_winner_orders() {
    use crate::career_documents::{DocumentMember, DocumentStore};

    tauri::async_runtime::block_on(async {
        for file_wins in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
            let reviews = Reviews::default();
            let original = reviewed_synthetic_cv(root, &adoption, &reviews);
            let draft = selected(root, &original);
            assert_eq!(read(root, |db| Ok(schema_version(db)?.1)).unwrap(), Some(2));
            assert!(matches!(
                reviews.save(root, &original.operation),
                Err(Error::DraftOwnsReview)
            ));
            let proposed = "Recorded exactly   five synthetic deliveries. 𐀀e\u{301}";
            let exact = append_authored_paragraph(root, &draft, proposed);
            assert_eq!(read(root, |db| Ok(schema_version(db)?.1)).unwrap(), Some(4));
            assert!(matches!(
                reviews.save(root, &original.operation),
                Err(Error::DraftOwnsReview)
            ));
            let file = export(&exact);
            present_file(&reviews, root, file.clone()).unwrap();
            assert!(matches!(
                reviews.save(root, &file.revision),
                Err(Error::DraftOwnsReview)
            ));
            save_fixture(root, "file-input.json", &file);
            let writer = if file_wins {
                PausedChild::start(root, "save-draft-file", "after-draft-file-marker")
            } else {
                PausedChild::start(root, "outdated-draft-file", "before-draft-file-marker")
            };
            let current =
                append_authored_paragraph(root, &exact, "Recorded six synthetic deliveries.");
            assert_ne!(current.head.operation, file.revision);
            let claimed = material_counts(root);
            assert_eq!(claimed.2, i64::from(file_wins));
            assert!(check_file(root, file.clone()).unwrap().document.is_none());
            assert!(reviews.check(root, &file.revision).unwrap().is_none());
            if file_wins {
                assert!(matches!(
                    save_file(&reviews, root, file.clone()),
                    Err(Error::WriteOutcomeUnknown)
                ));
            } else {
                assert!(matches!(
                    save_file(&reviews, root, file.clone()),
                    Err(Error::StaleParent)
                ));
            }
            assert_eq!(material_counts(root), claimed);
            assert!(!root.join("career-documents.sqlite3").exists());
            writer.release();
            if !file_wins {
                assert!(check_file(root, file).unwrap().document.is_none());
                assert_eq!(material_counts(root).2, 0);
                assert!(!root.join("career-documents.sqlite3").exists());
                continue;
            }

            let result = check_file(root, file.clone()).unwrap();
            let document = result.document.unwrap();
            assert!(
                matches!(result.origin, Some(FileOrigin::Generated {review}) if review == file.revision)
            );
            let exact_read = DocumentStore::new(root)
                .read_verified_members(&[DocumentMember {
                    file_version_id: document.file_version_id.clone(),
                    filename: document.filename.clone(),
                    content_digest: document.content_digest.clone(),
                }])
                .unwrap();
            assert_eq!(
                exact_read[0].bytes,
                lookup_in_test(root, &file.revision).bytes
            );
            assert!(authored_docx_body(&exact_read[0].bytes).contains(proposed));
            assert_eq!(
                exact_read[0].origin,
                crate::career_documents::DocumentOrigin::Generated {
                    review_operation: file.revision.operation_id.to_string(),
                    review_digest: file.revision.review_digest.clone(),
                }
            );
            assert!(matches!(
                reviews.save(root, &file.revision),
                Err(Error::DraftOwnsReview)
            ));
            assert_eq!(
                save_file(&reviews, root, file.clone())
                    .unwrap()
                    .document
                    .file_version_id,
                document.file_version_id
            );
            assert_eq!(material_counts(root), claimed);
            save_fixture(root, "file-version.json", &document.file_version_id);
            fs::rename(
                root.join("goal-vacancies.sqlite3"),
                root.join("held-vacancies.sqlite3"),
            )
            .unwrap();
            let materials = fs::read(root.join(super::super::FILE)).unwrap();
            let files = fs::read(root.join("career-documents.sqlite3")).unwrap();
            succeeded(child(root, "read-older-authored-file"));
            assert_eq!(fs::read(root.join(super::super::FILE)).unwrap(), materials);
            assert_eq!(
                fs::read(root.join("career-documents.sqlite3")).unwrap(),
                files
            );
        }
    });
}

#[test]
fn equal_generated_bytes_keep_edited_packets_local_and_cannot_authorize_contact() {
    use crate::campaign_document_packet::{self as packet, Member, Role};

    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let Scope::Campaign(campaign_id) = adoption.scope else {
            unreachable!()
        };
        let reviews = Reviews::default();
        let original = reviewed_synthetic_cv(root, &adoption, &reviews);
        let deterministic = reviews.save(root, &original.operation).unwrap();
        let draft = selected(root, &original);
        let changed =
            append_authored_paragraph(root, &draft, "Recorded a different synthetic total.");
        let restored = append_authored_paragraph(root, &changed, "Recorded the total.");
        let file = export(&restored);
        assert!(
            lookup_in_test(root, &file.revision)
                .draft
                .authored_wording
                .is_some()
        );
        assert_eq!(restored.review.content_digest, deterministic.content_digest);
        assert_ne!(file.revision, original.operation);
        assert!(check_file(root, file.clone()).unwrap().document.is_none());
        assert!(reviews.check(root, &file.revision).unwrap().is_none());
        assert_eq!(
            reviews
                .check(root, &original.operation)
                .unwrap()
                .unwrap()
                .file_version_id,
            deterministic.file_version_id
        );
        present_file(&reviews, root, file.clone()).unwrap();
        let authored = save_file(&reviews, root, file.clone()).unwrap().document;
        assert_ne!(authored.file_version_id, deterministic.file_version_id);
        assert_eq!(authored.content_digest, deterministic.content_digest);

        let packet = packet::Reviews::default();
        let exact_member = |saved: &super::super::StoredDocument| Member {
            role: Role::Cv,
            file_version_id: saved.file_version_id.clone(),
            filename: saved.filename.clone(),
            content_digest: saved.content_digest.clone(),
        };
        let letter_fact = fact(root, "Checked shipping allocations.");
        let letter = reviews
            .review(
                root,
                material(&adoption, Kind::Letter, vec![letter_fact.clone()]),
            )
            .unwrap();
        let letter = reviews.save(root, &letter.operation).unwrap();
        let letter_member = Member {
            role: Role::CoverLetter,
            file_version_id: letter.file_version_id,
            filename: letter.filename,
            content_digest: letter.content_digest,
        };
        let earlier = packet
            .review(
                root,
                campaign_id,
                adoption.assessment,
                &adoption.selection,
                &[exact_member(&deterministic), letter_member.clone()],
            )
            .unwrap();
        let earlier = packet.save(root, &earlier.operation).unwrap();
        let before = fs::read(root.join("career-documents.sqlite3")).unwrap();
        let local = packet
            .review(
                root,
                campaign_id,
                adoption.assessment,
                &adoption.selection,
                &[exact_member(&authored), letter_member],
            )
            .unwrap();
        assert_eq!(
            serde_json::to_value(&local).unwrap()["binding"]["localPreparation"],
            "edited_cv"
        );
        let local = packet.save(root, &local.operation).unwrap();
        let channel = |operation: &packet::Operation| {
            use crate::goal_agent::companion_delivery::{
                Packet, PacketContextInput, packet_context,
            };
            // The materials writer before this read held the whole folder.
            crate::lock_release::wait_for_lock_release(root);
            packet_context(
                root,
                PacketContextInput {
                    goal_id: Uuid::parse_str(&adoption.selection.goal_id).unwrap(),
                    campaign_id,
                    assessment_id: adoption.assessment,
                    packet: Packet {
                        packet_version_id: operation.packet_version_id,
                        review_digest: operation.review_digest.clone(),
                    },
                },
            )
            .unwrap()
        };
        // This campaign reports an email address. A browser form also requires
        // an official API observation, independently of the packet origin.
        assert!(earlier.allows_channel_context(root).unwrap());
        let earlier_context = channel(&earlier.operation);
        assert!(earlier_context.reference.is_none() && earlier_context.inspection_id.is_none());
        assert!(earlier_context.channel_review.is_none());
        assert!(!local.allows_channel_context(root).unwrap());
        let local_context = channel(&local.operation);
        assert!(local_context.reference.is_none() && local_context.inspection_id.is_none());
        assert!(local_context.channel_review.is_none());
        let substituted = packet::retain_equal_byte_member_for_approval_fixture(
            root,
            &earlier,
            exact_member(&authored),
        );
        assert_eq!(
            packet::check(root, &substituted.operation).unwrap(),
            Some(substituted.clone())
        );
        assert!(
            serde_json::to_value(&substituted).unwrap()["binding"]
                .get("localPreparation")
                .is_none()
        );
        assert!(!substituted.allows_channel_context(root).unwrap());
        let unmarked_context = channel(&substituted.operation);
        assert!(unmarked_context.reference.is_none() && unmarked_context.inspection_id.is_none());
        assert!(unmarked_context.channel_review.is_none());
        crate::goal_agent::tests::assert_synthetic_approval_holds_equal_byte_authored_file(
            root,
            &adoption.selection.goal_id,
            campaign_id,
            adoption.assessment,
            earlier.operation.clone(),
            substituted.operation,
        );
        assert_eq!(
            packet::check(root, &earlier.operation).unwrap(),
            Some(earlier.clone())
        );
        assert_eq!(
            fs::read(root.join("career-documents.sqlite3")).unwrap(),
            before
        );

        use crate::goal_agent::application_ways::{Browser, Form, Gmail, SavedPacket, describe};
        let ways = |operation: &packet::Operation| {
            crate::lock_release::wait_for_lock_release(root);
            let operation = operation.clone();
            describe(root, &SavedPacket::Documents { operation }, || {
                Browser::Paired
            })
            .unwrap()
        };
        let read = ways(&local.operation);
        assert!(read.gmail == Gmail::DocumentsLocal && read.form == Form::DocumentsLocal);
        // The letter was written from this fact.
        ProfileFactStore::new(root)
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: Some(letter_fact.id.clone()),
                expected_revision: Some(letter_fact.revision.clone()),
                kind: "employment".into(),
                contribution: "Corrected shipping allocations.".into(),
                source: "Synthetic work log".into(),
            })
            .unwrap();
        let read = ways(&earlier.operation);
        assert!(read.gmail == Gmail::DocumentsChanged);
        assert!(read.form == Form::DocumentsChanged);

        let connection = Connection::open(root.join(super::super::FILE)).unwrap();
        connection
            .execute(
                "DELETE FROM cv_draft_file_claims WHERE operation=?",
                [file.revision.operation_id.to_string()],
            )
            .unwrap();
        assert!(matches!(
            check_file(root, file.clone()),
            Err(Error::StoreUnavailable)
        ));
        assert!(matches!(
            reviews.check(root, &file.revision),
            Err(Error::StoreUnavailable)
        ));
        assert!(matches!(
            super::super::document_origin(
                root,
                &authored.file_version_id,
                &authored.content_digest
            ),
            Err(Error::StoreUnavailable)
        ));
    });
}

type CommitObserver = Box<dyn FnOnce(&Connection, i64)>;
thread_local! {
    static NEXT_COMMIT: std::cell::RefCell<Option<(std::path::PathBuf, CommitObserver)>> =
        std::cell::RefCell::new(None);
}

fn observe_next_commit(root: &Path, observer: impl FnOnce(&Connection, i64) + 'static) {
    NEXT_COMMIT.with(|next| {
        assert!(
            next.replace(Some((root.to_owned(), Box::new(observer))))
                .is_none()
        );
    });
}

pub(super) fn inspect_next_commit(root: &Path, connection: &Connection, expires_at: i64) {
    NEXT_COMMIT.with(|next| {
        let observer = next.borrow_mut().take();
        if let Some((expected, observe)) = observer {
            if expected == root {
                observe(connection, expires_at);
            } else {
                next.replace(Some((expected, observe)));
            }
        }
    });
}

#[cfg(target_os = "linux")]
#[path = "original_export_journeys.rs"]
mod original_export_journeys;
#[cfg(target_os = "linux")]
#[path = "original_export_processes.rs"]
mod original_processes;

#[path = "authored_storage_tests.rs"]
mod authored_storage;
pub(in crate::campaign_materials) use authored_storage::project_predecessor;

#[path = "saved_section_history_tests.rs"]
mod saved_section_history;

#[path = "section_membership_tests.rs"]
mod section_membership_reads;

#[path = "section_omission_tests.rs"]
mod section_omission;

#[path = "section_ancestry_tests.rs"]
mod section_ancestry;

#[path = "section_restore_tests.rs"]
mod section_restore;

#[path = "section_drag_baseline_tests.rs"]
mod section_drag_baseline;

#[path = "layout_preview_tests.rs"]
mod layout_preview_checks;

#[path = "graphical_file_tests.rs"]
mod graphical_files;

#[path = "packet_saved_cv_tests.rs"]
mod packet_saved_cv;

#[cfg(target_os = "linux")]
struct ReservationWriter {
    root: std::path::PathBuf,
    original: crate::store_file::StoreFile,
    identity: crate::store_file::Witness,
    pause_first: bool,
    before: usize,
    acquired: usize,
    file_route: Option<&'static str>,
}

#[cfg(target_os = "linux")]
thread_local! {
    static RESERVATION_WRITER: std::cell::RefCell<Option<ReservationWriter>> = const { std::cell::RefCell::new(None) };
}

#[cfg(target_os = "linux")]
fn reservation_writer_ready() {
    reservation_writer_pause("WRITER PREPARED");
}

#[cfg(target_os = "linux")]
fn reservation_writer_pause(message: &str) {
    use std::io::{BufRead, Write};
    println!("{message}");
    std::io::stdout().flush().unwrap();
    let mut reply = String::new();
    std::io::stdin()
        .lock()
        .take(18)
        .read_line(&mut reply)
        .unwrap();
    assert_eq!(reply, "continue\n");
    crate::applicant_enrollment_bootstrap::linux::anchor::workspace_birth::ordinary::require_disposable_publication_account().unwrap();
}

#[cfg(target_os = "linux")]
fn reservation_writer_arm(root: &Path, pause_first: bool) {
    RESERVATION_WRITER.with(|writer| {
        assert!(writer.borrow().is_none());
        let original = crate::store_file::StoreFile::bind(root, super::super::FILE, true).unwrap();
        let identity = original.witness().unwrap();
        *writer.borrow_mut() = Some(ReservationWriter {
            root: root.to_owned(),
            original,
            identity,
            pause_first,
            before: 0,
            acquired: 0,
            file_route: None,
        });
    });
}

#[cfg(target_os = "linux")]
fn reservation_writer_finish() -> (usize, usize) {
    RESERVATION_WRITER.with(|writer| {
        let writer = writer.borrow_mut().take().unwrap();
        (writer.before, writer.acquired)
    })
}

// Report the real branch taken by the ordinary Save dispatcher, never the
// requested route alone. The fallback's nested direct call is one attempt.
#[cfg(target_os = "linux")]
pub(crate) fn reservation_file_route(root: &Path, route: &'static str) {
    use std::io::Write;
    RESERVATION_WRITER.with(|writer| {
        let mut writer = writer.borrow_mut();
        let Some(writer) = writer.as_mut().filter(|writer| writer.root == root) else {
            return;
        };
        if let Some(previous) = writer.file_route {
            assert_eq!((previous, route), ("published-fallback", "direct-draft"));
            return;
        }
        writer.file_route = Some(route);
        println!("WRITER ROUTE {route}");
        std::io::stdout().flush().unwrap();
    });
}

// Pause after the real exclusive provenance directory creation, before its
// first record, so the independent supervisor can attach a watch to it.
#[cfg(target_os = "linux")]
pub(crate) fn reservation_file_directory(root: &Path) {
    RESERVATION_WRITER.with(|writer| {
        if writer.borrow().as_ref().is_some_and(|writer| {
            writer.root == root && writer.file_route == Some("published-owner")
        }) {
            reservation_writer_pause("WRITER EVIDENCE DIRECTORY");
        }
    });
}

// Called only by real domain write entry points. No synthetic SQL actor can
// issue the acquired marker on their behalf.
#[cfg(target_os = "linux")]
pub(crate) fn reservation_writer_point(root: &Path, point: &str, connection: Option<&Connection>) {
    use std::io::Write;
    RESERVATION_WRITER.with(|writer| {
        let mut writer = writer.borrow_mut();
        let Some(writer) = writer.as_mut().filter(|writer| writer.root == root) else {
            return;
        };
        if let Some(connection) = connection {
            // The Linux native StoreFile implementation uses symlink_metadata
            // exclusively. No additional inode descriptor can release this hold.
            assert!(
                writer.original.witness().unwrap() == writer.identity
                    && crate::career_document_db::original_handle(connection)
                    && !connection.is_autocommit()
                    && crate::career_document_db::reserved_byte_held(writer.identity.1)
            );
            writer.acquired += 1;
            // A direct file Save first acquires and releases the store's
            // schema transaction. Hold the later claim itself for this order.
            let chosen = match writer.file_route {
                Some(_) => point == "draft-file-begin",
                None => writer.acquired == 1,
            };
            if writer.pause_first && chosen {
                reservation_writer_pause(&format!("WRITER HELD {point}"));
            } else {
                println!("WRITER HELD {point}");
                std::io::stdout().flush().unwrap();
            }
        } else {
            writer.before += 1;
            println!("WRITER BEFORE {point}");
            std::io::stdout().flush().unwrap();
        }
    });
}
