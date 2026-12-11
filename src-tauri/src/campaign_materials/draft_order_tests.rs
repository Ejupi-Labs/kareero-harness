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
use std::{
    fs,
    io::{Cursor, Read},
    process::Command,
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
    save(
        root,
        SaveInput {
            binding: save_row.request.binding.clone(),
            request_id: save_row.request.request_id,
            payload_digest: save_row.payload_digest.clone(),
        },
    )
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

fn child(root: &Path, action: &str) -> std::process::Output {
    Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "campaign_materials::draft_order::tests::campaign_order_subprocess",
            "--nocapture",
        ])
        .env(CHILD_ROOT, root)
        .env(CHILD_ACTION, action)
        .output()
        .unwrap()
}

#[test]
fn campaign_order_subprocess() {
    let Some(root) = std::env::var_os(CHILD_ROOT) else {
        return;
    };
    let root = Path::new(&root);
    match std::env::var(CHILD_ACTION).unwrap().as_str() {
        "observe" => {
            let save: OrderSave =
                serde_json::from_slice(&fs::read(root.join("order-request.json")).unwrap())
                    .unwrap();
            assert!(matches!(
                observe(root, &save, None).observation,
                Observation::Unavailable
            ));
        }
        "settle" => {
            let save: OrderSave =
                serde_json::from_slice(&fs::read(root.join("order-request.json")).unwrap())
                    .unwrap();
            assert!(matches!(
                settle(root, &save).unwrap().outcome,
                SaveOutcome::Committed { .. }
            ));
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
