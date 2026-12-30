use super::*;
use crate::saved_cv_inspection::contract::{OpportunityContext, SavedBinding};
use rusqlite::Connection;
use std::{collections::BTreeMap, io::Write};

fn stores(root: &Path) -> BTreeMap<std::ffi::OsString, Vec<u8>> {
    fs::read_dir(root)
        .unwrap()
        .map(|row| row.unwrap())
        .filter(|row| row.file_type().unwrap().is_file())
        .map(|row| (row.file_name(), fs::read(row.path()).unwrap()))
        .collect()
}

fn saved(root: &Path, view: &DraftView) -> ExportReceipt {
    let reviews = Reviews::default();
    let input = export(view);
    present_file(&reviews, root, input.clone()).unwrap();
    save_file(&reviews, root, input).unwrap()
}

fn both(root: &Path, receipt: &ExportReceipt, expected: bool) -> Option<SavedBinding> {
    let before = stores(root);
    let context = &receipt.binding.scope.context;
    let anchor = HistoryAnchor {
        goal_id: Uuid::parse_str(&context.selection.goal_id).unwrap(),
        review: receipt.revision.clone(),
    };
    let record = recorded_review(root, anchor.goal_id, anchor.review.operation_id)
        .unwrap()
        .unwrap();
    let document = record.document.unwrap();
    assert_eq!(document, receipt.document);
    let mut result = None;
    for entry in [
        SavedCvEntry::Receipt(receipt),
        SavedCvEntry::History {
            anchor: &anchor,
            document: &document,
        },
    ] {
        let actual = read_historical_saved_cv(root, entry);
        if expected {
            let verified = actual.expect("expected the original direct Campaign file");
            let binding = verified.version.binding();
            assert_eq!(
                binding.opportunity.context,
                OpportunityContext::Campaign {
                    campaign_id: context.campaign_id.unwrap().to_string()
                }
            );
            assert_eq!(binding.opportunity.goal_id, context.selection.goal_id);
            assert_eq!(binding.opportunity.vacancy_id, context.selection.vacancy_id);
            assert_eq!(
                binding.opportunity.selection_revision,
                context.selection.revision
            );
            assert_eq!(
                binding.opportunity.assessment_id,
                context.assessment_id.to_string()
            );
            assert_eq!(
                binding.review.operation_id,
                receipt.revision.operation_id.to_string()
            );
            assert_eq!(binding.review.review_digest, receipt.revision.review_digest);
            assert_eq!(binding.generated_origin, binding.review);
            assert_eq!(binding.file_version_id, receipt.document.file_version_id);
            assert_eq!(binding.content_digest, receipt.document.content_digest);
            if let Some(previous) = result.replace(binding.clone()) {
                assert_eq!(&previous, binding);
            }
        } else {
            assert!(
                matches!(actual, Err(HistoricalFileError::CampaignUnavailable)),
                "a missing or contradictory Campaign proof must stay unresolved"
            );
        }
    }
    assert_eq!(before, stores(root));
    result
}

#[test]
fn direct_campaign_history_retains_the_original_after_the_head_and_publication_change() {
    tauri::async_runtime::block_on(async {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let view = section_revisions::reviewed_sections(root, false).await;
        let original = saved(root, &view);
        let first = both(root, &original, true).unwrap();
        let target = &view.head.order[1];
        let hidden = membership_save(root, &view, omit(&view, target));
        let shortened = saved(root, &hidden);
        let second = both(root, &shortened, true).unwrap();
        let restored = membership_save(
            root,
            &hidden,
            restore(&hidden, target, view.head.order.clone()),
        );
        let later = saved(root, &restored);
        let third = both(root, &later, true).unwrap();
        assert_eq!(first.content_digest, third.content_digest);
        assert_ne!(first.file_version_id, third.file_version_id);
        assert_ne!(first.review, third.review);
        let campaign = view.binding.scope.context.campaign_id.unwrap();
        draft_order_fixture::retain_newer_observation(root, campaign, false);
        // The latest plan and vacancy are not the saved historical source.
        Connection::open(root.join("campaigns.sqlite3"))
            .unwrap()
            .execute("UPDATE campaigns SET revision=revision+1", [])
            .unwrap();
        Connection::open(root.join("goal-vacancies.sqlite3"))
            .unwrap()
            .execute("DELETE FROM vacancies", [])
            .unwrap();
        for (receipt, binding) in [(&original, first), (&shortened, second), (&later, third)] {
            assert_eq!(both(root, receipt, true), Some(binding));
        }
        let original_anchor = HistoryAnchor {
            goal_id: Uuid::parse_str(&view.binding.scope.context.selection.goal_id).unwrap(),
            review: original.revision.clone(),
        };
        let before = stores(root);
        assert!(
            read_historical_saved_cv(
                root,
                SavedCvEntry::History {
                    anchor: &original_anchor,
                    document: &later.document,
                }
            )
            .is_err()
        );
        let mut crossed = original;
        let scope = &mut crossed.binding.scope.context;
        scope.panta_context_id = scope.campaign_id.take();
        assert!(read_historical_saved_cv(root, SavedCvEntry::Receipt(&crossed)).is_err());
        assert_eq!(before, stores(root));
    });
}

#[test]
fn direct_campaign_history_requires_the_original_assessment_authorization_and_publication() {
    tauri::async_runtime::block_on(async {
        #[cfg(unix)]
        let directory = {
            use std::os::unix::fs::PermissionsExt;
            tempfile::Builder::new()
                .permissions(fs::Permissions::from_mode(0o700))
                .tempdir()
                .unwrap()
        };
        #[cfg(not(unix))]
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let view = section_revisions::reviewed_sections(root, false).await;
        let receipt = saved(root, &view);
        let file = root.join("campaigns.sqlite3");
        let original = fs::read(&file).unwrap();
        let rows = [
            "DELETE FROM requests WHERE json_extract(receipt,'$.kind')='vacancy_assessment'",
            "UPDATE requests SET digest=lower(hex(zeroblob(32))) WHERE json_extract(receipt,'$.kind')='vacancy_assessment'",
            "UPDATE requests SET receipt=json_set(receipt,'$.assessment.rank',1) WHERE json_extract(receipt,'$.kind')='vacancy_assessment'",
            "UPDATE requests SET receipt=json_set(receipt,'$.assessment.binding.goalId','c58a8771-7099-4749-ac53-fe82a7006812') WHERE json_extract(receipt,'$.kind')='vacancy_assessment'",
            "UPDATE requests SET receipt=json_set(receipt,'$.semanticState','completed') WHERE json_extract(receipt,'$.kind')='vacancy_assessment'",
            "DELETE FROM requests WHERE json_extract(receipt,'$.status')='review'",
            "DELETE FROM requests WHERE json_extract(receipt,'$.status')='authorized'",
            "UPDATE requests SET digest=lower(hex(zeroblob(32))) WHERE json_extract(receipt,'$.status')='authorized'",
            "INSERT INTO requests SELECT 'c58a8771-7099-4749-ac53-fe82a7006812',digest,receipt FROM requests WHERE json_extract(receipt,'$.status')='authorized'",
            "DELETE FROM requests WHERE id LIKE 'campaign-publication-producer:%'",
            "UPDATE requests SET digest=lower(hex(zeroblob(32))) WHERE id LIKE 'campaign-publication-producer:%'",
            "UPDATE attempts SET status='uncertain'",
            "UPDATE attempts SET evidence=json_set(evidence,'$.postings[0].observation.text','Changed after the save')",
            "UPDATE attempts SET evidence=json_insert(evidence,'$.postings[#]',json_extract(evidence,'$.postings[0]'))",
        ];
        for sql in rows {
            let db = Connection::open(&file).unwrap();
            assert_eq!(db.execute(sql, []).unwrap(), 1, "{sql}");
            drop(db);
            both(root, &receipt, false);
            fs::write(&file, &original).unwrap();
        }
        fs::remove_file(&file).unwrap();
        both(root, &receipt, false);
        assert!(!file.exists());
        // A recreated fixture needs the same private mode regardless of the runner's umask.
        let mut restore = fs::OpenOptions::new();
        restore.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            restore.mode(0o600);
        }
        restore.open(&file).unwrap().write_all(&original).unwrap();
        both(root, &receipt, true);
    });
}

#[test]
fn direct_campaign_history_cannot_treat_retained_assessment_only_as_direct() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let adoption = draft_order_fixture::assessment_only(root, goal(root), "42").await;
        let reviewed = reviewed_synthetic_cv(root, &adoption, &Reviews::default());
        let view = selected(root, &reviewed);
        let receipt = saved(root, &view);
        both(root, &receipt, false);
    });
}

#[test]
fn direct_campaign_history_detects_contradictory_plan_receipts_and_limits_the_snapshot() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let view = section_revisions::reviewed_sections(root, false).await;
        let receipt = saved(root, &view);
        let scope = &view.binding.scope.context;
        let goal = Uuid::parse_str(&scope.selection.goal_id).unwrap();
        let other = draft_order_fixture::current_campaign(root, goal, "43").await;
        let Scope::Campaign(other_id) = other.scope else {
            unreachable!()
        };
        assert_ne!(Some(other_id), scope.campaign_id);
        let file = root.join("campaigns.sqlite3");
        let original = fs::read(&file).unwrap();
        both(root, &receipt, true);

        let mut db = Connection::open(&file).unwrap();
        let tx = db.transaction().unwrap();
        let count: i64 = tx
            .query_row("SELECT count(*) FROM requests", [], |row| row.get(0))
            .unwrap();
        for _ in count..1024 {
            assert_eq!(tx.execute(
                "INSERT INTO requests SELECT ?1,digest,receipt FROM requests
                 WHERE json_extract(receipt,'$.status')='review' AND json_extract(receipt,'$.campaignId')=?2
                 ORDER BY rowid LIMIT 1", params![Uuid::new_v4().to_string(),other_id.to_string()],
            ).unwrap(),1);
        }
        tx.commit().unwrap();
        drop(db);
        both(root, &receipt, true);
        let db = Connection::open(&file).unwrap();
        assert_eq!(db.execute(
            "INSERT INTO requests SELECT ?1,digest,receipt FROM requests ORDER BY rowid DESC LIMIT 1",
            [Uuid::new_v4().to_string()],
        ).unwrap(),1);
        drop(db);
        both(root, &receipt, false);

        for sql in [
            "UPDATE requests SET receipt=hex(zeroblob(131073)) WHERE json_extract(receipt,'$.status')='review' AND json_extract(receipt,'$.campaignId')=?1",
            "INSERT INTO requests SELECT '4644897e-b554-468a-a481-43fd0ec602d6',digest,json_remove(receipt,'$.status') FROM requests WHERE json_extract(receipt,'$.status')='authorized' AND json_extract(receipt,'$.campaignId')=?1",
            "INSERT INTO requests SELECT '4644897e-b554-468a-a481-43fd0ec602d6',digest,receipt FROM requests WHERE json_extract(receipt,'$.status')='review' AND json_extract(receipt,'$.campaignId')=?1",
        ] {
            fs::write(&file, &original).unwrap();
            let db = Connection::open(&file).unwrap();
            assert_eq!(
                db.execute(sql, [scope.campaign_id.unwrap().to_string()])
                    .unwrap(),
                1
            );
            drop(db);
            both(root, &receipt, false);
        }
    });
}

#[test]
fn direct_campaign_history_reconstructs_the_frozen_selection_from_the_original_official_source() {
    use crate::campaign::matching::historical_file::{SavedCampaign, read};
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let view = section_revisions::reviewed_sections(root, false).await;
        let receipt = saved(root, &view);
        let draft = &view.review.draft;
        let scope = &receipt.binding.scope;
        let input = SavedCampaign {
            campaign_id: scope.context.campaign_id.unwrap(),
            assessment_id: scope.context.assessment_id,
            selection: &scope.context.selection,
            publication: &scope.publication,
            eligibility: &draft.eligibility,
            source: &draft.source,
            facts: &draft.facts,
        };
        let before = stores(root);
        for changed in [
            "provider",
            "time",
            "unbound origin",
            "wrong posting",
            "unverified",
            "unavailable",
        ] {
            let mut source = draft.source.clone();
            match changed {
                "provider" => source.provider = "Panta".into(),
                "time" => source.last_checked_at = None,
                "unbound origin" => {
                    source.source.as_mut().unwrap().source_url =
                        Some("https://unrelated.example/role".into())
                }
                "wrong posting" => source.posting_index = Some(1),
                "unverified" => source.official_source = None,
                "unavailable" => source.reference_state = "unavailable".into(),
                _ => unreachable!(),
            }
            let mut crossed = scope.context.selection.clone();
            crossed.revision = crate::assessment_store::evidence_revision(&source).unwrap();
            crossed.posting_index = source.posting_index;
            assert!(
                read(
                    root,
                    SavedCampaign {
                        source: &source,
                        selection: &crossed,
                        ..input
                    }
                )
                .is_err(),
                "{changed}"
            );
        }
        read(root, input).unwrap();
        assert_eq!(before, stores(root));
    });
}

fn changed_discovery(changes: &[&str]) {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let view = section_revisions::reviewed_sections(root, false).await;
        let receipt = saved(root, &view);
        let file = root.join("campaigns.sqlite3");
        let original = fs::read(&file).unwrap();
        for sql in changes {
            let db = Connection::open(&file).unwrap();
            assert_eq!(db.execute(sql, []).unwrap(), 1, "{sql}");
            drop(db);
            both(root, &receipt, false);
            fs::write(&file, &original).unwrap();
        }
        both(root, &receipt, true);
    });
}

#[test]
fn direct_campaign_history_requires_full_admission_and_distinct_eligible_leads() {
    changed_discovery(&[
        "UPDATE attempts SET evidence=json_set(evidence,'$.leadRejection','campaign_scope_or_limit')",
        "UPDATE attempts SET evidence=json_set(evidence,'$.rejection','access_denied')",
        "UPDATE attempts SET evidence=json_insert(evidence,'$.leads[#]',json_extract(evidence,'$.leads[0]'))",
        "UPDATE attempts SET evidence=json_insert(evidence,'$.leads[#]',json_object('sourceUrl','https://outside.example/jobs/8','title','Another role'))",
        "UPDATE attempts SET evidence=json_set(evidence,'$.leads[0].title','')",
        "UPDATE attempts SET evidence=json_set(evidence,'$.discoveryDiagnostic.counts.webCompleted',2,'$.discoveryDiagnostic.counts.webCalls',2)",
        "UPDATE attempts SET evidence=json_set(evidence,'$.usage.outputTokens',2049)",
        "UPDATE attempts SET evidence=json_set(evidence,
            '$.partial',json_object('reason','unfinished_search_items','searchBudget',json_object('maxWebCalls',1,'maxOutputTokens',2048)),
            '$.discoveryDiagnostic.partialReason','unfinished_search_items',
            '$.discoveryDiagnostic.partialValidation',json_object('phase','final_answer','commentaryMessages',1,'outputText',1,'citations',1,'outsideScope',0),
            '$.discoveryDiagnostic.counts',json_set(json_extract(evidence,'$.discoveryDiagnostic.counts'),
            '$.webCalls',2,'$.webCompleted',1,'$.webCompletedSearch',1,'$.webActionSearch',2,'$.webSearching',1,'$.webIncomplete',1,
            '$.assistantMessages',2,'$.messageCompleted',2,'$.outputText',2,'$.citation',2,'$.offsetScalarValid',2))",
    ]);
}

#[test]
fn direct_campaign_history_requires_the_selected_attempt_within_its_original_window() {
    changed_discovery(&[
        "UPDATE attempts SET started=due-1",
        "UPDATE attempts SET due=due-1",
        "UPDATE attempts SET started=(SELECT json_extract(receipt,'$.plan.expiresAt') FROM requests WHERE json_extract(receipt,'$.status')='review')",
        "UPDATE requests SET receipt=json_set(receipt,'$.nextDue',json_extract(receipt,'$.nextDue')+1) WHERE json_extract(receipt,'$.status')='authorized'",
    ]);
}

#[test]
fn direct_campaign_history_requires_the_actual_producer_before_one_exact_assessment() {
    changed_discovery(&[
        "UPDATE requests SET rowid=0 WHERE id LIKE 'campaign-publication-producer:%'",
        "UPDATE requests SET rowid=100 WHERE id LIKE 'campaign-publication-producer:%'",
        "INSERT INTO requests SELECT '28d22998-21ec-48d2-aedf-ccc245e229a2',digest,receipt FROM requests WHERE json_extract(receipt,'$.kind')='vacancy_assessment'",
    ]);
}

#[test]
fn direct_campaign_history_applies_the_authorized_plan_even_beside_an_eligible_sibling() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let view = section_revisions::reviewed_sections(root, false).await;
        let receipt = saved(root, &view);
        let file = root.join("campaigns.sqlite3");
        let original = fs::read(&file).unwrap();
        let campaign = receipt.binding.scope.context.campaign_id.unwrap();
        for (change, expected) in [
            ("ordinary", true),
            ("goal-bound", true),
            ("changed query", true),
            ("excluded domain", false),
            ("invalid budget", false),
            ("expired", false),
            ("invalid interval", false),
        ] {
            fs::write(&file, &original).unwrap();
            let db = Connection::open(&file).unwrap();
            let (id, raw):(String,String) = db.query_row(
                "SELECT id,receipt FROM requests WHERE json_extract(receipt,'$.status')='review'",
                [],|row| Ok((row.get(0)?,row.get(1)?))
            ).unwrap();
            let mut review: serde_json::Value = serde_json::from_str(&raw).unwrap();
            let revision = review["revision"].as_i64().unwrap();
            let mut plan: campaign::Plan = serde_json::from_value(review["plan"].clone()).unwrap();
            assert_eq!(db.execute("INSERT INTO requests(rowid,id,digest,receipt) SELECT 0,?1,digest,receipt FROM requests WHERE id=?2",params![Uuid::new_v4().to_string(),id]).unwrap(),1);
            match change {
                "changed query" => plan.query = "another eligible search".into(),
                "excluded domain" => plan.allowed_domains = vec!["excluded.example".into()],
                "invalid budget" => {
                    plan.search_budget = Some(
                        serde_json::from_value(json!({"maxWebCalls":0,"maxOutputTokens":2048}))
                            .unwrap(),
                    );
                    review["effectiveSearchBudget"] = json!(plan.search_budget);
                }
                "expired" => {
                    plan.expires_at = db
                        .query_row("SELECT due FROM attempts", [], |row| row.get(0))
                        .unwrap()
                }
                "invalid interval" => plan.interval_minutes = 0,
                _ => {}
            }
            let digest = evidence_digest(&("review", campaign, revision, &plan)).unwrap();
            review["reviewDigest"] = json!(digest);
            review["plan"] = json!(plan);
            let approval = ("authorize", campaign, revision, &digest);
            let authorized = if change == "goal-bound" {
                evidence_digest(&(approval, plan.goal_id)).unwrap()
            } else {
                evidence_digest(&approval).unwrap()
            };
            assert_eq!(
                db.execute(
                    "UPDATE requests SET digest=?1,receipt=?2 WHERE id=?3",
                    params![digest, review.to_string(), id]
                )
                .unwrap(),
                1
            );
            assert_eq!(db.execute("UPDATE requests SET digest=?1 WHERE json_extract(receipt,'$.status')='authorized'",[authorized]).unwrap(),1);
            drop(db);
            both(root, &receipt, expected);
        }
    });
}

// Construct a retained plan and both ordinary request digests using the native wire format.
fn retained_schedule(db: &Connection, runs: u8, first_due: i64, next_revision: bool) -> i64 {
    let raw: String = db
        .query_row(
            "SELECT receipt FROM requests WHERE json_extract(receipt,'$.status')='review'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let mut review: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let campaign = review["campaignId"].as_str().unwrap().to_owned();
    let revision = review["revision"].as_i64().unwrap() + i64::from(next_revision);
    let mut plan: campaign::Plan = serde_json::from_value(review["plan"].clone()).unwrap();
    plan.max_runs = runs;
    let digest = evidence_digest(&("review", &campaign, revision, &plan)).unwrap();
    let authorization = evidence_digest(&("authorize", &campaign, revision, &digest)).unwrap();
    review["revision"] = json!(revision);
    review["plan"] = json!(plan);
    review["reviewDigest"] = json!(digest);
    let approval = json!({"version":1,"status":"authorized","campaignId":campaign,
                        "revision":revision+1,"nextDue":first_due});
    for (status, hash, value) in [
        ("review", digest, review),
        ("authorized", authorization, approval),
    ] {
        let changed = if next_revision {
            db.execute(
                "INSERT INTO requests VALUES(?1,?2,?3)",
                params![Uuid::new_v4().to_string(), hash, value.to_string()],
            )
        } else {
            db.execute("UPDATE requests SET digest=?1,receipt=?2 WHERE json_extract(receipt,'$.status')=?3",
                params![hash,value.to_string(),status])
        };
        assert_eq!(changed.unwrap(), 1);
    }
    assert_eq!(
        db.execute(
            "UPDATE campaigns SET plan=?1, revision=?2",
            params![serde_json::to_string(&plan).unwrap(), revision + 1]
        )
        .unwrap(),
        1
    );
    i64::from(plan.interval_minutes) * 60
}

#[test]
fn direct_campaign_history_follows_actual_starts_up_to_the_exact_selected_run() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let view = section_revisions::reviewed_sections(root, false).await;
        let receipt = saved(root, &view);
        let file = root.join("campaigns.sqlite3");
        let original = fs::read(&file).unwrap();
        for (runs, position, change, expected) in [
            (1, 1, "late start", true),
            (2, 2, "late start", true),
            (3, 3, "late start", true),
            (64, 64, "late start", true),
            (2, 1, "later claim", true),
            (2, 1, "misplaced claim", false),
            (1, 1, "missing first", false),
            (1, 2, "over limit", false),
            (3, 3, "gap", false),
            (3, 3, "premature", false),
            (3, 3, "missing middle", false),
            // A later run stays provable after one whose reply was lost.
            (2, 2, "unsettled", true),
            (2, 2, "claimed", true),
            // A run which sent nothing spent none, and its one record stands
            // for the whole stretch.
            (1, 2, "unsent stretch", true),
        ] {
            fs::write(&file, &original).unwrap();
            let mut db = Connection::open(&file).unwrap();
            let tx = db.transaction().unwrap();
            let (selected,step):(i64,i64)=tx.query_row(
                "SELECT started-5,json_extract(plan,'$.intervalMinutes')*60 FROM attempts JOIN campaigns ON campaigns.id=attempts.campaign",
                [],|row|Ok((row.get(0)?,row.get(1)?))
            ).unwrap();
            let first =
                selected - (position - 1) * (step + 7) - i64::from(change == "missing first");
            assert_eq!(retained_schedule(&tx, runs, first, false), step);
            assert_eq!(
                tx.execute("UPDATE attempts SET rowid=100,due=?1", [selected])
                    .unwrap(),
                1
            );
            for index in 1..position {
                if index == 2 && change == "missing middle" {
                    continue;
                }
                let due = first + (index - 1) * (step + 7);
                let started = due
                    + 7
                    + if index == 1 {
                        match change {
                            "gap" => -1,
                            "premature" => 1,
                            _ => 0,
                        }
                    } else {
                        0
                    };
                let status = match change {
                    "unsettled" => "uncertain",
                    "claimed" => "claimed",
                    _ => "unavailable",
                };
                let mut evidence =
                    json!({"leads":[],"model":null,"usage":null,"rejection":null,"postings":[]});
                let mut kept = due;
                if change == "unsent stretch" {
                    evidence["notSentSinceDue"] = json!(due);
                    kept += 3;
                }
                assert_eq!(tx.execute(
                    "INSERT INTO attempts(rowid,id,campaign,revision,due,started,status,evidence)
                     SELECT ?1,?2,campaign,revision,?3,?4,?5,?6 FROM attempts WHERE rowid=100",
                    params![index,Uuid::new_v4().to_string(),kept,started,status,evidence.to_string()]
                ).unwrap(),1);
            }
            if matches!(change, "later claim" | "misplaced claim") {
                let slot = if change == "later claim" { 101 } else { 99 };
                assert_eq!(tx.execute(
                    "INSERT INTO attempts(rowid,id,campaign,revision,due,started,status,evidence)
                     SELECT ?1,?2,campaign,revision,started+?3,started+?3,'claimed',?4
                     FROM attempts WHERE rowid=100",
                    params![slot,Uuid::new_v4().to_string(),step,
                        json!({"leads":[],"model":null,"usage":null,"rejection":null,"postings":[]}).to_string()]
                ).unwrap(),1);
            }
            tx.execute(
                "UPDATE campaigns SET used=?1,next_due=?2",
                params![
                    position - i64::from(change == "unsent stretch"),
                    selected + 5 + step
                ],
            )
            .unwrap();
            tx.commit().unwrap();
            drop(db);
            both(root, &receipt, expected);
        }
    });
}

#[test]
fn direct_campaign_history_allows_supersession_only_after_its_first_assessment() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let view = section_revisions::reviewed_sections(root, false).await;
        let receipt = saved(root, &view);
        let file = root.join("campaigns.sqlite3");
        let original = fs::read(&file).unwrap();
        for (change, expected) in [
            ("later", true),
            ("unselected", true),
            ("later missing fields", true),
            ("before producer", false),
            ("before missing status", false),
            ("before missing owner", false),
            ("before missing fields", false),
            ("before assessment", false),
        ] {
            fs::write(&file, &original).unwrap();
            let db = Connection::open(&file).unwrap();
            let next = db
                .query_row("SELECT started+2 FROM attempts", [], |row| row.get(0))
                .unwrap();
            retained_schedule(&db, 1, next, true);
            if !change.starts_with("later") {
                assert_eq!(db.execute(
                    "UPDATE requests SET rowid=100 WHERE json_extract(receipt,'$.kind')='vacancy_assessment'",[]
                ).unwrap(),1);
            }
            if change == "unselected" {
                db.execute("DELETE FROM requests WHERE json_extract(receipt,'$.status')='authorized' AND json_extract(receipt,'$.revision')=2",[]).unwrap();
                db.execute("UPDATE campaigns SET revision=1", []).unwrap();
            }
            if change.contains("missing") {
                let path = match change {
                    "before missing status" => "'$.status'",
                    "before missing owner" => "'$.campaignId'",
                    _ => "'$.campaignId','$.status'",
                };
                assert_eq!(
                    db.execute(
                        &format!(
                            "UPDATE requests SET receipt=json_remove(receipt,{path})
                              WHERE json_extract(receipt,'$.status')='authorized'
                              AND json_extract(receipt,'$.revision')=2"
                        ),
                        [],
                    )
                    .unwrap(),
                    1
                );
            }
            if change == "before producer" {
                db.execute(
                    "UPDATE requests SET rowid=99 WHERE id LIKE 'campaign-publication-producer:%'",
                    [],
                )
                .unwrap();
            }
            drop(db);
            both(root, &receipt, expected);
        }
    });
}

#[test]
fn direct_campaign_history_counts_authorizations_for_other_reviewed_policies() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let view = section_revisions::reviewed_sections(root, false).await;
        let receipt = saved(root, &view);
        let file = root.join("campaigns.sqlite3");
        let original = fs::read(&file).unwrap();
        for goal_bound in [false, true] {
            fs::write(&file, &original).unwrap();
            let db = Connection::open(&file).unwrap();
            let raw: String = db
                .query_row(
                    "SELECT receipt FROM requests WHERE json_extract(receipt,'$.status')='review'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            let mut review: serde_json::Value = serde_json::from_str(&raw).unwrap();
            let campaign = receipt.binding.scope.context.campaign_id.unwrap();
            let revision = review["revision"].as_i64().unwrap();
            let mut plan: campaign::Plan = serde_json::from_value(review["plan"].clone()).unwrap();
            plan.matching = None;
            let digest = evidence_digest(&("review", campaign, revision, &plan)).unwrap();
            review["plan"] = json!(plan);
            review["reviewDigest"] = json!(digest);
            db.execute(
                "INSERT INTO requests(rowid,id,digest,receipt) VALUES(0,?1,?2,?3)",
                params![Uuid::new_v4().to_string(), digest, review.to_string()],
            )
            .unwrap();
            drop(db);
            both(root, &receipt, true);

            // The request digest still identifies a competing authorization
            // even if the returned receipt itself has lost its status and owner.
            let input = ("authorize", campaign, revision, &digest);
            let approval = if goal_bound {
                evidence_digest(&(input, plan.goal_id)).unwrap()
            } else {
                evidence_digest(&input).unwrap()
            };
            let db = Connection::open(&file).unwrap();
            assert_eq!(db.execute(
                "INSERT INTO requests SELECT ?1,?2,json_remove(receipt,'$.campaignId','$.status')
                 FROM requests WHERE json_extract(receipt,'$.status')='authorized'",
                params![Uuid::new_v4().to_string(),approval],
            ).unwrap(),1);
            drop(db);
            both(root, &receipt, false);
        }
    });
}

#[test]
fn direct_campaign_history_requires_a_possible_successful_discovery() {
    changed_discovery(&[
        "UPDATE attempts SET evidence=json_set(evidence,'$.model','')",
        "UPDATE attempts SET evidence=json_set(evidence,'$.model','   ')",
        "UPDATE attempts SET evidence=json_set(evidence,'$.discoveryDiagnostic.modelRelation','other')",
        "UPDATE attempts SET evidence=json_set(evidence,'$.discoveryDiagnostic.modelRelation','invalid')",
        "UPDATE attempts SET evidence=json_set(evidence,'$.discoveryDiagnostic.modelRelation','missing')",
        "UPDATE attempts SET evidence=json_set(evidence,'$.discoveryDiagnostic.webSearchBillingState','invalid')",
        "UPDATE attempts SET evidence=json_set(evidence,'$.discoveryDiagnostic.usageState','invalid')",
    ]);
}

#[test]
fn direct_campaign_history_holds_contradictory_recorded_usage() {
    changed_discovery(&[
        "UPDATE attempts SET evidence=json_set(evidence,'$.usage.totalTokens',0)",
        "UPDATE attempts SET evidence=json_set(evidence,'$.usage',
            json('{\"inputTokens\":18446744073709551615,\"outputTokens\":1,\"totalTokens\":0}'))",
        "UPDATE attempts SET evidence=json_set(evidence,'$.discoveryDiagnostic.usageState','valid',
            '$.discoveryDiagnostic.usage',json_object('inputTokens',7,'outputTokens',3,'totalTokens',9))",
        "UPDATE attempts SET evidence=json_set(evidence,'$.discoveryDiagnostic.usageState','valid',
            '$.discoveryDiagnostic.usage',json_object('inputTokens',6,'outputTokens',4,'totalTokens',10))",
        "UPDATE attempts SET evidence=json_set(evidence,'$.usage',null,'$.discoveryDiagnostic.usageState','valid',
            '$.discoveryDiagnostic.usage',json_object('inputTokens',1,'outputTokens',2049,'totalTokens',2050))",
    ]);
}

#[test]
fn direct_campaign_history_rejects_usage_that_the_same_diagnostic_marks_missing() {
    changed_discovery(&[
        "UPDATE attempts SET evidence=json_set(evidence,
            '$.discoveryDiagnostic.usageState','missing',
            '$.discoveryDiagnostic.usage',json_extract(evidence,'$.usage'))",
        "UPDATE attempts SET evidence=json_set(evidence,'$.usage',null,
            '$.discoveryDiagnostic.usageState','missing',
            '$.discoveryDiagnostic.usage',json_object('inputTokens',0,'outputTokens',0,'totalTokens',0))",
    ]);
}

#[test]
fn direct_campaign_history_rejects_an_explicitly_missing_billable_count_even_at_zero() {
    changed_discovery(&[
        "UPDATE attempts SET evidence=json_set(evidence,
            '$.discoveryDiagnostic.webSearchBillingState','missing',
            '$.discoveryDiagnostic.webSearchBillableRequests',0)",
        "UPDATE attempts SET evidence=json_set(evidence,
            '$.discoveryDiagnostic.webSearchBillingState','missing',
            '$.discoveryDiagnostic.webSearchBillableRequests',2)",
    ]);
}

#[test]
fn direct_campaign_history_keeps_original_alias_and_optional_accounting_without_live_settings() {
    tauri::async_runtime::block_on(async {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let view = section_revisions::reviewed_sections(root, false).await;
        let receipt = saved(root, &view);
        let file = root.join("campaigns.sqlite3");
        let original = fs::read(&file).unwrap();
        for sql in [
            "UPDATE attempts SET evidence=json_remove(json_set(evidence,
                '$.discoveryDiagnostic.webSearchBillableRequests',0),'$.discoveryDiagnostic.webSearchBillingState')",
            "UPDATE attempts SET evidence=json_remove(json_set(evidence,
                '$.discoveryDiagnostic.webSearchBillableRequests',2),'$.discoveryDiagnostic.webSearchBillingState')",
            "UPDATE attempts SET evidence=json_set(evidence,
                '$.discoveryDiagnostic.webSearchBillingState','valid',
                '$.discoveryDiagnostic.webSearchBillableRequests',null,
                '$.discoveryDiagnostic.usageState','valid','$.discoveryDiagnostic.usage',null)",
            "UPDATE attempts SET evidence=json_remove(evidence,'$.usage','$.discoveryDiagnostic.usage',
                '$.discoveryDiagnostic.webSearchBillingState','$.discoveryDiagnostic.webSearchBillableRequests')",
            "UPDATE attempts SET evidence=json_set(evidence,'$.discoveryDiagnostic.usageState','valid',
                '$.discoveryDiagnostic.usage',json_extract(evidence,'$.usage'))",
            "UPDATE attempts SET evidence=json_remove(json_set(evidence,'$.discoveryDiagnostic.usageState','valid',
                '$.discoveryDiagnostic.usage',json_extract(evidence,'$.usage')),'$.usage')",
            "UPDATE attempts SET evidence=json_set(evidence,'$.model','previous/model:1.0',
                '$.discoveryDiagnostic.modelRelation','known_alias')",
        ] {
            let db=Connection::open(&file).unwrap();
            assert_eq!(db.execute(sql,[]).unwrap(),1);
            drop(db);
            both(root,&receipt,true);
            fs::write(&file,&original).unwrap();
        }
    });
}
