use super::*;
use crate::campaign_materials::{
    letter_draft::{
        self,
        tests::{anchor as letter_anchor, request as letter_request, wording as letter_wording},
    },
    standalone_letter::{
        self,
        tests::{letter_fixture, store_bytes},
    },
    storage_schema::Catalogue,
};
use rusqlite::types::Value as SqlValue;
use serde_json::{Value, json};
use std::{cell::Cell, collections::BTreeMap, rc::Rc};

fn catalogue(root: &Path) -> Catalogue {
    let bound = store(root, false).unwrap().unwrap();
    storage_schema::recognize(&bound.db).unwrap()
}

fn letter_input(fixture: &standalone_letter::tests::LetterFixture) -> letter_draft::SaveInput {
    letter_request(
        letter_anchor(fixture, fixture.originals[0].0.clone()),
        None,
        letter_wording(
            "  Exact opening.\nSecond line.",
            "A synthetic reason.",
            "Kind regards",
        ),
    )
}

fn cv_parent(root: &Path, fixture: &standalone_letter::tests::LetterFixture) -> DraftView {
    let reviewed = Reviews::default().present(root, &fixture.cv).unwrap();
    selected(root, &reviewed)
}

fn prepared_wording(root: &Path, parent: &DraftView, proposed: &str) -> wording::Review {
    let mut input = wording_input(parent, proposed);
    input.target.emitted_ordinal = 1;
    wording::review(root, input).unwrap()
}

fn save_reply(root: &Path, input: letter_draft::SaveInput) -> Value {
    serde_json::to_value(letter_draft::save(root, input).unwrap()).unwrap()
}

fn letter_revision(reply: &Value) -> Uuid {
    serde_json::from_value(reply["outcome"]["revision"]["id"].clone()).unwrap()
}

// A closed test projection of one predecessor catalogue. The predecessor's
// own tables and native rows were populated by the real handlers above. Only
// empty foreign-feature tables are removed on the disposable seeding copy.
pub(in crate::campaign_materials) fn project_predecessor(root: &Path, target: Catalogue) {
    let mut bound = store(root, true).unwrap().unwrap();
    let tx = bound
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    assert_eq!(storage_schema::recognize(&tx).unwrap(), Catalogue::Authored);
    let tables = match target {
        Catalogue::CvWording => [("letter_draft_saves", Some("letter_draft_revisions"))],
        Catalogue::LetterDraft => [("cv_wording_saves", None)],
        _ => panic!("expected one real predecessor catalogue"),
    };
    for (first, second) in tables {
        for table in std::iter::once(first).chain(second) {
            let count: i64 = tx
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(
                count, 0,
                "predecessor projection cannot remove {table} records"
            );
            tx.execute(&format!("DROP TABLE {table}"), []).unwrap();
        }
    }
    tx.pragma_update(None, "user_version", 3).unwrap();
    assert_eq!(storage_schema::recognize(&tx).unwrap(), target);
    tx.commit().unwrap();
    bound.recheck().unwrap();
}

fn unchanged_adjacent(before: &BTreeMap<String, Vec<u8>>, root: &Path) {
    let mut prior = before.clone();
    let mut later = store_bytes(root);
    prior.remove(super::super::super::FILE);
    later.remove(super::super::super::FILE);
    assert_eq!(prior, later);
}

fn projected_cv_v3(
    root: &Path,
    fixture: &standalone_letter::tests::LetterFixture,
) -> wording::ReceiptInput {
    let parent = cv_parent(root, fixture);
    let proposal = prepared_wording(root, &parent, "Inspected every incoming delivery.");
    let key = wording_key(&proposal);
    wording::stage(root, approved_wording(&proposal)).unwrap();
    wording::commit(root, key.clone()).unwrap();
    project_predecessor(root, Catalogue::CvWording);
    key
}

#[test]
fn mixed_authored_storage_preserves_original_receipts_and_the_two_parent_rules() {
    tauri::async_runtime::block_on(async {
        let cv_profile = tempfile::tempdir().unwrap();
        let root = cv_profile.path();
        let fixture = letter_fixture(root, false).await;
        let original_file = fixture.originals[0].1.clone();
        let previous_key = projected_cv_v3(root, &fixture);
        let before = store_bytes(root);
        let previous = wording::check(root, &previous_key).unwrap().unwrap();
        assert!(
            standalone_letter::read_active(
                root,
                letter_anchor(&fixture, fixture.originals[0].0.clone())
            )
            .is_ok()
        );
        assert_eq!(store_bytes(root), before);
        let first = letter_input(&fixture);
        let new = save_reply(root, first.clone());
        assert_eq!(catalogue(root), Catalogue::Authored);
        assert_eq!(wording::check(root, &previous_key).unwrap(), Some(previous));
        assert_eq!(save_reply(root, first), new);
        assert_eq!(
            Reviews::default()
                .check(root, &fixture.originals[0].0)
                .unwrap(),
            Some(original_file)
        );
        unchanged_adjacent(&before, root);

        let letter_profile = tempfile::tempdir().unwrap();
        let root = letter_profile.path();
        let fixture = letter_fixture(root, true).await;
        let first = letter_input(&fixture);
        let first_reply = save_reply(root, first.clone());
        let r1 = letter_revision(&first_reply);
        let original = letter_anchor(&fixture, fixture.originals[0].0.clone());
        let second = letter_request(
            original.clone(),
            Some(r1),
            letter_wording("Winning wording", "", ""),
        );
        let r2 = letter_revision(&save_reply(root, second));
        project_predecessor(root, Catalogue::LetterDraft);
        let before = store_bytes(root);
        assert_eq!(save_reply(root, first), first_reply);
        let losing = letter_request(
            original,
            Some(r1),
            letter_wording("Exact losing wording", "", ""),
        );
        let outcome = letter_draft::save_at_admission(
            root,
            losing.clone(),
            || {
                assert_eq!(catalogue(root), Catalogue::Authored);
                assert_eq!(
                    save_reply(root, losing.clone())["outcome"]["status"],
                    "pending"
                );
            },
            crate::campaign::now,
        )
        .unwrap();
        let outcome = serde_json::to_value(outcome).unwrap();
        assert_eq!(outcome["outcome"]["status"], "conflict");
        assert_eq!(outcome["outcome"]["current"]["id"], json!(r2));
        assert_eq!(outcome["intended"]["opening"], "Exact losing wording");
        assert_eq!(save_reply(root, losing), outcome);
        assert_eq!(storage_counts(root), (0, 3, 2));
        unchanged_adjacent(&before, root);
    });
}

fn storage_counts(root: &Path) -> (i64, i64, i64) {
    read(root, |db| db.query_row("SELECT (SELECT count(*) FROM cv_wording_saves), (SELECT count(*) FROM letter_draft_saves), (SELECT count(*) FROM letter_draft_revisions)", [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .map_err(|_| Error::StoreUnavailable)).unwrap().unwrap()
}

fn sample_fenced_admission(
    root: &Path,
    offset: i64,
    table: &'static str,
    request: Uuid,
) -> impl FnOnce() -> i64 {
    let sampled = Rc::new(Cell::new(None));
    let observed = sampled.clone();
    observe_next_commit(root, move |db, expiry| {
        assert_eq!(storage_schema::recognize(db).unwrap(), Catalogue::Authored);
        assert_eq!(
            schema_version(db).unwrap(),
            (super::super::super::APP, 4, 10)
        );
        let rows: Vec<String> = db
            .prepare(&format!("SELECT outcome FROM {table} WHERE request=?"))
            .unwrap()
            .query_map([request.to_string()], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(rows.len(), 1);
        let state: Value = serde_json::from_str(&rows[0]).unwrap();
        let tag = if table == "cv_wording_saves" {
            "state"
        } else {
            "status"
        };
        assert_eq!(state[tag], "pending");
        observed.set(Some(expiry));
    });
    move || {
        sampled
            .get()
            .expect("observed exact Pending before the live expiry fence")
            + offset
    }
}

#[test]
fn last_authority_tick_rolls_back_both_catalogue_and_pending_on_each_v3_lineage() {
    tauri::async_runtime::block_on(async {
        for (cv_first, panta) in [(true, false), (false, true)] {
            for offset in [-1, 0, 1] {
                let profile = tempfile::tempdir().unwrap();
                let root = profile.path();
                let fixture = letter_fixture(root, panta).await;
                if cv_first {
                    save_reply(root, letter_input(&fixture));
                    let parent = cv_parent(root, &fixture);
                    project_predecessor(root, Catalogue::LetterDraft);
                    let proposal = prepared_wording(root, &parent, "A verified new CV passage.");
                    let before = store_bytes(root);
                    let clock = sample_fenced_admission(
                        root,
                        offset,
                        "cv_wording_saves",
                        proposal.wording.request.request_id,
                    );
                    let result = wording::stage_at_commit(root, approved_wording(&proposal), clock);
                    if offset < 0 {
                        assert_eq!(result.unwrap().outcome, wording::Outcome::Pending);
                        assert_eq!(catalogue(root), Catalogue::Authored);
                        assert_eq!(storage_counts(root), (1, 1, 1));
                    } else {
                        assert_eq!(result.unwrap_err(), Error::StaleEvidence);
                        assert_eq!(catalogue(root), Catalogue::LetterDraft);
                        assert!(
                            wording::check(root, &wording_key(&proposal))
                                .unwrap()
                                .is_none()
                        );
                        assert_eq!(store_bytes(root), before);
                    }
                    unchanged_adjacent(&before, root);
                } else {
                    projected_cv_v3(root, &fixture);
                    let input = letter_input(&fixture);
                    let id = serde_json::from_value(
                        serde_json::to_value(&input).unwrap()["requestId"].clone(),
                    )
                    .unwrap();
                    let before = store_bytes(root);
                    let clock = sample_fenced_admission(root, offset, "letter_draft_saves", id);
                    let result = letter_draft::save_at_admission(
                        root,
                        input.clone(),
                        || {
                            assert_eq!(offset, -1);
                            assert_eq!(storage_counts(root), (1, 1, 0));
                            assert_eq!(
                                save_reply(root, input.clone())["outcome"]["status"],
                                "pending"
                            );
                        },
                        clock,
                    );
                    if offset < 0 {
                        assert_eq!(
                            serde_json::to_value(result.unwrap()).unwrap()["outcome"]["status"],
                            "saved"
                        );
                        assert_eq!(storage_counts(root), (1, 1, 1));
                    } else {
                        assert_eq!(result.unwrap_err(), Error::StaleEvidence);
                        assert_eq!(catalogue(root), Catalogue::CvWording);
                        assert_eq!(store_bytes(root), before);
                    }
                    unchanged_adjacent(&before, root);
                }
            }
        }
    });
}

#[test]
fn a_competing_cv_order_blocks_new_wording_admission_before_any_upgrade() {
    tauri::async_runtime::block_on(async {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        let adoption = draft_order_fixture::current_campaign(root, goal(root), "42").await;
        let reviews = Reviews::default();
        let original = selected(root, &reviewed_synthetic_cv(root, &adoption, &reviews));
        let reviewed = prepared_wording(root, &original, "A verified earlier CV edit.");
        let original_key = wording_key(&reviewed);
        wording::stage(root, approved_wording(&reviewed)).unwrap();
        wording::commit(root, original_key.clone()).unwrap();
        let current = reopen(root, &original);
        project_predecessor(root, Catalogue::CvWording);
        let proposed = prepared_wording(root, &current, "A competing CV edit.");
        save_fixture(
            root,
            "materials-cv-input.json",
            &approved_wording(&proposed),
        );
        let stage_actor =
            PausedChild::start(root, "materials-cv-stale", "wording-before-current-source");
        let reordered = stage(
            root,
            request(&current, current.head.order.iter().rev().cloned().collect()),
        )
        .unwrap();
        settle(root, &reordered).unwrap();
        let winner = reopen(root, &original);
        assert_ne!(winner.head.operation, current.head.operation);
        assert_eq!(catalogue(root), Catalogue::CvWording);
        let before = fs::read(root.join(super::super::super::FILE)).unwrap();
        stage_actor.release();
        assert_eq!(catalogue(root), Catalogue::CvWording);
        assert!(
            wording::check(root, &wording_key(&proposed))
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            wording::check(root, &original_key)
                .unwrap()
                .unwrap()
                .outcome,
            wording::Outcome::Committed { .. }
        ));
        assert_eq!(
            fs::read(root.join(super::super::super::FILE)).unwrap(),
            before
        );
        let live = prepared_wording(root, &winner, "A current CV edit.");
        assert_eq!(
            wording::stage(root, approved_wording(&live))
                .unwrap()
                .outcome,
            wording::Outcome::Pending
        );
        assert_eq!(catalogue(root), Catalogue::Authored);
    });
}

fn replace_captured_letter_field(root: &Path, field: &str, value: &str, request: &Value) {
    let bound = store(root, true).unwrap().unwrap();
    let column = match field {
        "intent" | "outcome" | "original" => field,
        _ => panic!("expected a test field from the real letter schema"),
    };
    assert_eq!(
        bound
            .db
            .execute(
                &format!("UPDATE letter_draft_saves SET {column}=? WHERE request=?"),
                params![value, request.as_str().unwrap()]
            )
            .unwrap(),
        1
    );
    bound.recheck().unwrap();
}

#[test]
fn malformed_present_letter_request_refuses_before_new_admission_in_both_exact_catalogues() {
    tauri::async_runtime::block_on(async {
        for panta in [true, false] {
            let profile = tempfile::tempdir().unwrap();
            let root = profile.path();
            let fixture = letter_fixture(root, panta).await;
            let input = letter_input(&fixture);
            let expected = save_reply(root, input.clone());
            let mut changed = serde_json::to_value(&input).unwrap();
            changed["wording"]["opening"] = json!("A changed request");
            let different: letter_draft::SaveInput = serde_json::from_value(changed).unwrap();
            if panta {
                project_predecessor(root, Catalogue::LetterDraft);
            }
            let encoded = serde_json::to_value(&input).unwrap();
            let id = &encoded["requestId"];
            let recorded = {
                let bound = store(root, false).unwrap().unwrap();
                bound
                    .db
                    .query_row(
                        "SELECT original,intent,outcome FROM letter_draft_saves WHERE request=?",
                        [id.as_str().unwrap()],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, String>(1)?,
                                row.get::<_, String>(2)?,
                            ))
                        },
                    )
                    .unwrap()
            };
            assert_eq!(save_reply(root, input.clone()), expected);
            assert_eq!(
                letter_draft::save(root, different.clone()).unwrap_err(),
                Error::RequestConflict
            );
            save_fixture(root, "materials-letter-input.json", &input);
            for (field, malformed, original) in [
                ("original", "a".repeat(37), &recorded.0),
                ("original", Uuid::new_v4().to_string(), &recorded.0),
                ("intent", format!("{}a", "é".repeat(30000)), &recorded.1),
                ("intent", "{invalid wording".into(), &recorded.1),
                ("outcome", "o".repeat(129), &recorded.2),
                ("outcome", "{invalid outcome".into(), &recorded.2),
                ("outcome", r#"{"status":"unknown"}"#.into(), &recorded.2),
            ] {
                replace_captured_letter_field(root, field, &malformed, id);
                let before = store_bytes(root);
                // The absent branch would hit the unreleased barrier and fail.
                let result = subprocess(root, "materials-letter-malformed")
                    .env(CHILD_BARRIER, "letter-after-absent")
                    .output()
                    .unwrap();
                succeeded(result);
                assert_eq!(
                    letter_draft::save(root, different.clone()).unwrap_err(),
                    Error::StoreUnavailable
                );
                assert_eq!(store_bytes(root), before);
                replace_captured_letter_field(root, field, original, id);
            }
            let fresh = letter_request(
                letter_anchor(&fixture, fixture.originals[0].0.clone()),
                Some(letter_revision(&expected)),
                letter_wording("A genuinely absent fresh intent", "", ""),
            );
            assert_eq!(save_reply(root, fresh)["outcome"]["status"], "saved");
            assert_eq!(catalogue(root), Catalogue::Authored);
            assert_eq!(storage_counts(root), (0, 2, 2));
        }
    });
}

#[test]
fn a_malformed_exact_id_inserted_after_absence_is_held_under_the_locked_check() {
    tauri::async_runtime::block_on(async {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        let fixture = letter_fixture(root, false).await;
        save_reply(root, letter_input(&fixture));
        project_predecessor(root, Catalogue::LetterDraft);
        let input = letter_request(
            letter_anchor(&fixture, fixture.originals[1].0.clone()),
            None,
            letter_wording("An otherwise eligible first intent", "", ""),
        );
        save_fixture(root, "materials-letter-input.json", &input);
        let actor = PausedChild::start(root, "materials-letter-malformed", "letter-after-absent");
        let encoded = serde_json::to_value(&input).unwrap();
        let bound = store(root, true).unwrap().unwrap();
        bound
            .db
            .execute(
                "INSERT INTO letter_draft_saves(request,original,intent,outcome) VALUES(?,?,?,?)",
                params![
                    encoded["requestId"].as_str().unwrap(),
                    fixture.originals[1].0.operation_id.to_string(),
                    serde_json::to_string(&input).unwrap(),
                    "bad outcome"
                ],
            )
            .unwrap();
        drop(bound);
        let before = fs::read(root.join(super::super::super::FILE)).unwrap();
        actor.release();
        assert_eq!(catalogue(root), Catalogue::LetterDraft);
        assert_eq!(
            fs::read(root.join(super::super::super::FILE)).unwrap(),
            before
        );
    });
}

#[test]
fn competing_cv_and_letter_processes_upgrade_once_in_either_order() {
    tauri::async_runtime::block_on(async {
        for prior in [
            Catalogue::CvDraft,
            Catalogue::CvWording,
            Catalogue::LetterDraft,
        ] {
            for cv_first in [true, false] {
                let profile = tempfile::tempdir().unwrap();
                let root = profile.path();
                let fixture = letter_fixture(root, !cv_first).await;
                let prior_cv = if prior.has_cv_wording() {
                    Some(projected_cv_v3(root, &fixture))
                } else {
                    None
                };
                let prior_letter = if prior.has_letter_drafts() {
                    let input = letter_input(&fixture);
                    let saved = save_reply(root, input.clone());
                    project_predecessor(root, Catalogue::LetterDraft);
                    Some((input, saved))
                } else {
                    None
                };
                let parent = cv_parent(root, &fixture);
                assert_eq!(catalogue(root), prior);
                let cv = prepared_wording(root, &parent, "A verified concurrent CV passage.");
                let cv_key = wording_key(&cv);
                let mut cover = letter_request(
                    letter_anchor(&fixture, fixture.originals[1].0.clone()),
                    None,
                    letter_wording("A verified concurrent letter opening.", "", ""),
                );
                if prior == Catalogue::CvDraft {
                    // The same textual UUID in each typed ledger retains its own receipt.
                    let mut independent = serde_json::to_value(&cover).unwrap();
                    independent["requestId"] = json!(cv_key.request_id);
                    cover = serde_json::from_value(independent).unwrap();
                }
                save_fixture(root, "materials-cv-input.json", &approved_wording(&cv));
                save_fixture(root, "materials-letter-input.json", &cover);
                let cv_actor =
                    PausedChild::start(root, "materials-cv", "wording-stage-after-absent");
                let letter_actor =
                    PausedChild::start(root, "materials-letter", "letter-after-absent");
                match cv_first {
                    true => {
                        cv_actor.release();
                        assert_eq!(catalogue(root), Catalogue::Authored);
                        letter_actor.release();
                    }
                    false => {
                        letter_actor.release();
                        assert_eq!(catalogue(root), Catalogue::Authored);
                        cv_actor.release();
                    }
                }
                assert_eq!(catalogue(root), Catalogue::Authored);
                assert_eq!(
                    wording::check(root, &cv_key).unwrap().unwrap().outcome,
                    wording::Outcome::Pending
                );
                assert_eq!(save_reply(root, cover)["outcome"]["status"], "saved");
                assert_eq!(
                    storage_counts(root),
                    (
                        1 + i64::from(prior_cv.is_some()),
                        1 + i64::from(prior_letter.is_some()),
                        1 + i64::from(prior_letter.is_some())
                    )
                );
                if let Some(key) = prior_cv {
                    assert!(matches!(
                        wording::check(root, &key).unwrap().unwrap().outcome,
                        wording::Outcome::Committed { .. }
                    ));
                }
                if let Some((intent, exact)) = prior_letter {
                    assert_eq!(save_reply(root, intent), exact);
                }
            }
        }
    });
}

// Capture the original v3 rows, including native storage types, DOCX bytes and
// row identities. SQLite may reuse the contents of unallocated pages on rollback.
fn cv_wording_predecessor_rows(root: &Path) -> BTreeMap<&'static str, Vec<Vec<SqlValue>>> {
    predecessor_rows(
        root,
        &[
            "material_reviews",
            "cv_drafts",
            "cv_draft_revisions",
            "cv_order_saves",
            "cv_draft_file_claims",
            "cv_wording_saves",
        ],
    )
}

fn predecessor_rows(
    root: &Path,
    tables: &[&'static str],
) -> BTreeMap<&'static str, Vec<Vec<SqlValue>>> {
    let bound = store(root, false).unwrap().unwrap();
    let mut snapshot = BTreeMap::new();
    for &table in tables {
        let query = format!("SELECT rowid, * FROM {table} ORDER BY rowid");
        let mut statement = bound.db.prepare(&query).unwrap();
        let columns = statement.column_count();
        let rows = statement
            .query_map([], |row| {
                (0..columns).map(|column| row.get(column)).collect()
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        snapshot.insert(table, rows);
    }
    snapshot
}

#[test]
fn interrupted_materials_upgrade_holds_the_hot_original_and_recovers_only_the_offline_copy() {
    verify_interrupted_letter_upgrade_on_offline_copy("materials-interrupt-upgrade", 86);
}

#[test]
fn interruption_after_the_first_letter_table_recovers_the_original_cv_wording_catalogue() {
    verify_interrupted_letter_upgrade_on_offline_copy("materials-interrupt-after-first-ddl", 87);
}

fn verify_interrupted_letter_upgrade_on_offline_copy(action: &str, expected_exit: i32) {
    tauri::async_runtime::block_on(async {
        let profile = tempfile::tempdir().unwrap();
        let root = profile.path();
        let fixture = letter_fixture(root, false).await;
        let cv = projected_cv_v3(root, &fixture);
        let prior = wording::check(root, &cv).unwrap().unwrap();
        let letter = letter_input(&fixture);
        save_fixture(root, "materials-letter-input.json", &letter);
        let leaf = super::super::super::FILE;
        let original = fixture.originals[0].0.clone();
        assert_eq!(catalogue(root), Catalogue::CvWording);
        let predecessor_rows = cv_wording_predecessor_rows(root);
        let before = store_bytes(root);
        let observed = child(root, action);
        assert_eq!(
            observed.status.code(),
            Some(expected_exit),
            "{}",
            String::from_utf8_lossy(&observed.stderr)
        );
        let hot = store_bytes(root);
        let journal = &hot[&format!("{leaf}-journal")];
        assert!(
            journal.len() > 512
                && journal.starts_with(&[0xd9, 0xd5, 0x05, 0xf9, 0x20, 0xa1, 0x63, 0xd7]),
            "expected the interrupted writer's initialized rollback journal"
        );
        assert!(
            before[leaf] != hot[leaf],
            "the interrupted writer did not flush a dirty page"
        );
        assert!(matches!(store(root, false), Err(Error::StoreUnavailable)));
        assert_eq!(
            letter_draft::save(root, letter.clone()).unwrap_err(),
            Error::StoreUnavailable
        );
        assert!(
            store_bytes(root) == hot,
            "refused operations changed the original hot files"
        );
        let offline = tempfile::tempdir().unwrap();
        for name in hot.keys() {
            fs::copy(root.join(name), offline.path().join(name)).unwrap();
        }
        {
            let recovered = Connection::open_with_flags(
                offline.path().join(leaf),
                rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                    | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
            .unwrap();
            let integrity: String = recovered
                .pragma_query_value(None, "integrity_check", |row| row.get(0))
                .unwrap();
            assert_eq!(integrity, "ok");
        }
        let recovered_bytes = store_bytes(offline.path());
        assert_eq!(catalogue(offline.path()), Catalogue::CvWording);
        assert_eq!(wording::check(offline.path(), &cv).unwrap(), Some(prior));
        assert_eq!(
            Reviews::default().check(offline.path(), &original).unwrap(),
            Some(fixture.originals[0].1.clone())
        );
        assert!(
            cv_wording_predecessor_rows(offline.path()) == predecessor_rows,
            "recovery changed v3 rows"
        );
        assert!(
            store_bytes(offline.path()) == recovered_bytes,
            "passive checks changed the recovered copy"
        );
        unchanged_adjacent(&before, offline.path());
        let requested = serde_json::to_value(&letter).unwrap();
        let saved = save_reply(offline.path(), letter.clone());
        assert_eq!(saved["outcome"]["status"], "saved");
        assert_eq!(saved["requestId"], requested["requestId"]);
        assert_eq!(saved["original"], serde_json::to_value(&original).unwrap());
        assert_eq!(saved["expectedParent"], requested["expectedParent"]);
        assert_eq!(saved["outcome"]["revision"]["ordinal"], 1);
        assert_eq!(
            saved["outcome"]["revision"]["parent"],
            requested["expectedParent"]
        );
        assert_eq!(
            saved["outcome"]["revision"]["wording"],
            requested["wording"]
        );
        assert_eq!(catalogue(offline.path()), Catalogue::Authored);
        assert_eq!(storage_counts(offline.path()), (1, 1, 1));
        assert!(
            cv_wording_predecessor_rows(offline.path()) == predecessor_rows,
            "letter Save changed v3 rows"
        );
        let after_save = store_bytes(offline.path());
        assert_eq!(save_reply(offline.path(), letter), saved);
        assert!(
            store_bytes(offline.path()) == after_save,
            "replay changed the recovered copy"
        );
        unchanged_adjacent(&before, offline.path());
        assert!(
            store_bytes(root) == hot,
            "copy recovery or Save changed the original hot files"
        );
    });
}

#[test]
fn a_committed_upgrade_with_a_lost_reply_keeps_one_exact_pending_request_in_each_domain() {
    tauri::async_runtime::block_on(async {
        let letter_profile = tempfile::tempdir().unwrap();
        let root = letter_profile.path();
        let fixture = letter_fixture(root, false).await;
        let prior_cv = projected_cv_v3(root, &fixture);
        let input = letter_input(&fixture);
        save_fixture(root, "materials-letter-input.json", &input);
        assert_eq!(
            child(root, "materials-letter-lost-admission").status.code(),
            Some(19)
        );
        assert_eq!(catalogue(root), Catalogue::Authored);
        let before = store_bytes(root);
        assert_eq!(save_reply(root, input)["outcome"]["status"], "pending");
        assert_eq!(storage_counts(root), (1, 1, 0));
        assert!(matches!(
            wording::check(root, &prior_cv).unwrap().unwrap().outcome,
            wording::Outcome::Committed { .. }
        ));
        assert_eq!(store_bytes(root), before);

        let cv_profile = tempfile::tempdir().unwrap();
        let root = cv_profile.path();
        let fixture = letter_fixture(root, true).await;
        let original = letter_input(&fixture);
        let exact = save_reply(root, original.clone());
        project_predecessor(root, Catalogue::LetterDraft);
        let parent = cv_parent(root, &fixture);
        let cv = prepared_wording(root, &parent, "A verified CV passage after recovery.");
        let staged = approved_wording(&cv);
        save_fixture(root, "materials-cv-input.json", &staged);
        assert_eq!(
            child(root, "materials-cv-lost-admission").status.code(),
            Some(19)
        );
        assert_eq!(catalogue(root), Catalogue::Authored);
        let before = store_bytes(root);
        let prior = wording::check(root, &wording_key(&cv)).unwrap().unwrap();
        assert_eq!(prior.outcome, wording::Outcome::Pending);
        assert_eq!(wording::stage(root, staged).unwrap(), prior);
        assert_eq!(storage_counts(root), (1, 1, 1));
        assert_eq!(save_reply(root, original), exact);
        assert_eq!(store_bytes(root), before);
    });
}

fn original_cv_command(executable: &std::ffi::OsStr, root: &Path, action: &str) {
    succeeded(
        Command::new(executable)
            .args([
                "--exact",
                "campaign_materials::draft_order::tests::campaign_order_subprocess",
                "--nocapture",
            ])
            .env(CHILD_ROOT, root)
            .env(CHILD_ACTION, action)
            .output()
            .unwrap(),
    );
}

fn copy_closed_predecessor(root: &Path) -> tempfile::TempDir {
    let copy = tempfile::tempdir().unwrap();
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        assert!(entry.file_type().unwrap().is_file());
        fs::copy(entry.path(), copy.path().join(entry.file_name())).unwrap();
    }
    assert!(
        store_bytes(copy.path()) == store_bytes(root),
        "closed predecessor copy differs from its source"
    );
    copy
}

fn original_cv_wording(
    executable: &std::ffi::OsStr,
    root: &Path,
    proposal: &wording::Review,
    commit: bool,
) {
    save_fixture(root, "wording-stage.json", &approved_wording(proposal));
    let mut expected = json!({
        "wording": proposal.wording, "reviewDigest": proposal.review_digest,
        "accuracyConfirmed": true, "outcome": { "state": "pending" },
    });
    save_fixture(root, "wording-expected-replay.json", &expected);
    original_cv_command(executable, root, "repeat-wording-admission");
    if commit {
        save_fixture(root, "wording-commit.json", &wording_key(proposal));
        expected["outcome"] = json!({"state": "committed", "revision": proposal.wording.candidate});
        save_fixture(root, "wording-expected-replay.json", &expected);
        original_cv_command(executable, root, "repeat-wording-settlement");
    }
}

async fn upgrade_historical_cv_wording(panta: bool) {
    let executable =
        std::env::var_os("KAREERO_MATERIALS_PREDECESSOR_CV").expect("pinned CV predecessor");
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let fixture = letter_fixture(root, panta).await;
    assert_eq!(
        matches!(
            &fixture.scope,
            crate::campaign_document_packet::Scope::Panta { .. }
        ),
        panta
    );
    let reviews = Reviews::default();
    reviews.present(root, &fixture.cv).unwrap();
    let deterministic_file = reviews.save(root, &fixture.cv).unwrap();
    let parent = cv_parent(root, &fixture);

    let first = prepared_wording(root, &parent, "Earlier approved native wording.");
    original_cv_wording(&executable, root, &first, true);
    let first_head = reopen(root, &parent);
    assert_eq!(first_head.head.operation, first.wording.candidate);
    let older_file = export(&first_head);
    save_fixture(root, "file-input.json", &older_file);
    original_cv_command(&executable, root, "save-draft-file");
    let older_document = check_file(root, older_file.clone())
        .unwrap()
        .document
        .unwrap();

    let restored = prepared_wording(root, &first_head, &fixture.request.facts[0].wording);
    original_cv_wording(&executable, root, &restored, true);
    let restored_head = reopen(root, &parent);
    assert_eq!(restored_head.head.operation, restored.wording.candidate);
    let equal_file = export(&restored_head);
    save_fixture(root, "file-input.json", &equal_file);
    original_cv_command(&executable, root, "save-draft-file");
    let equal_document = check_file(root, equal_file.clone())
        .unwrap()
        .document
        .unwrap();
    assert_ne!(equal_file.revision, fixture.cv);
    assert_ne!(
        equal_document.file_version_id,
        deterministic_file.file_version_id
    );
    assert_eq!(
        equal_document.content_digest,
        deterministic_file.content_digest
    );
    assert_eq!(
        lookup_in_test(root, &equal_file.revision).bytes,
        lookup_in_test(root, &fixture.cv).bytes
    );

    let pending = prepared_wording(
        root,
        &restored_head,
        "Pending wording from the earlier native writer.",
    );
    original_cv_wording(&executable, root, &pending, false);
    save_fixture(root, "file-input.json", &older_file);
    save_fixture(root, "file-version.json", &older_document.file_version_id);
    original_cv_command(&executable, root, "read-older-authored-file");
    assert_eq!(catalogue(root), Catalogue::CvWording);
    let first_key = wording_key(&first);
    let restored_key = wording_key(&restored);
    let pending_key = wording_key(&pending);
    let prior = wording::check(root, &pending_key).unwrap().unwrap();
    assert_eq!(prior.outcome, wording::Outcome::Pending);
    let check_predecessor = |root: &Path| {
        assert_eq!(
            wording::check(root, &first_key).unwrap().unwrap().outcome,
            wording::Outcome::Committed {
                revision: first.wording.candidate.clone()
            }
        );
        assert_eq!(
            wording::check(root, &restored_key)
                .unwrap()
                .unwrap()
                .outcome,
            wording::Outcome::Committed {
                revision: restored.wording.candidate.clone()
            }
        );
        assert_eq!(
            wording::check(root, &pending_key).unwrap(),
            Some(prior.clone())
        );
        assert_eq!(
            wording::latest(root, parent.binding.clone()).unwrap(),
            Some(prior.clone())
        );
        assert_eq!(
            check_file(root, older_file.clone())
                .unwrap()
                .document
                .as_ref(),
            Some(&older_document)
        );
        assert_eq!(
            check_file(root, equal_file.clone())
                .unwrap()
                .document
                .as_ref(),
            Some(&equal_document)
        );
        assert_eq!(
            reviews.check(root, &fixture.cv).unwrap().as_ref(),
            Some(&deterministic_file)
        );
    };
    let rows = cv_wording_predecessor_rows(root);
    let before = store_bytes(root);
    check_predecessor(root);
    assert!(
        store_bytes(root) == before,
        "passive read changed the original CV history"
    );
    let copy = copy_closed_predecessor(root);
    let root = copy.path();
    let letter = letter_input(&fixture);
    let saved = save_reply(root, letter.clone());
    assert_eq!(saved["outcome"]["status"], "saved");
    assert_eq!(catalogue(root), Catalogue::Authored);
    assert_eq!(storage_counts(root), (3, 1, 1));
    assert!(
        cv_wording_predecessor_rows(root) == rows,
        "letter admission rewrote the earlier CV history"
    );
    let after = store_bytes(root);
    check_predecessor(root);
    assert_eq!(save_reply(root, letter), saved);
    assert!(
        store_bytes(root) == after,
        "exact replay changed the upgraded CV profile"
    );
    unchanged_adjacent(&before, root);
    assert!(
        store_bytes(profile.path()) == before,
        "the native CV predecessor profile changed"
    );
    println!(
        "Earlier CV writer ({}): committed requests {} and {}, pending request {}; preserved older file {} and equal-byte files {} and {}",
        if panta { "Panta" } else { "Campaign" },
        first_key.request_id,
        restored_key.request_id,
        pending_key.request_id,
        older_document.file_version_id,
        equal_document.file_version_id,
        deterministic_file.file_version_id,
    );
}

fn upgrade_historical_letter_draft(scope: &str) {
    let executable = std::env::var_os("KAREERO_MATERIALS_PREDECESSOR_LETTER")
        .expect("pinned letter predecessor");
    let profile = tempfile::tempdir().unwrap();
    succeeded(Command::new(executable).args([
        "--exact", "campaign_materials::standalone_letter::tests::renderer_invocation::bundled_letter_command_preserves_typed_original_and_passive_history", "--nocapture",
    ]).env("KAREERO_STANDALONE_LETTER_TEST_SCOPE", scope)
        .env("XDG_DATA_HOME", profile.path()).output().unwrap());
    let predecessor = profile.path().join(env!("KAREERO_DESKTOP_IDENTIFIER"));
    let frozen = store_bytes(&predecessor);
    let copy = copy_closed_predecessor(&predecessor);
    let root = copy.path();
    // The historical command ends by withholding this original file to exercise passive History.
    fs::rename(
        root.join("retained-vacancies.sqlite3"),
        root.join("goal-vacancies.sqlite3"),
    )
    .unwrap();
    assert_eq!(catalogue(root), Catalogue::LetterDraft);
    let (letter, saved_outcome, original_cv, originals) = {
        let bound = store(root, false).unwrap().unwrap();
        let (intent, outcome): (String, String) = bound
            .db
            .query_row("SELECT intent,outcome FROM letter_draft_saves", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        let mut reviews = bound.db.prepare(
            "SELECT operation,review_digest FROM material_reviews WHERE json_extract(record,'$.request.kind')=? ORDER BY operation",
        ).unwrap();
        let operation = |row: &rusqlite::Row<'_>| -> rusqlite::Result<Operation> {
            let id: String = row.get(0)?;
            Ok(Operation {
                operation_id: Uuid::parse_str(&id).unwrap(),
                review_digest: row.get(1)?,
            })
        };
        let cv = reviews.query_row(["cv"], operation).unwrap();
        let letters = reviews
            .query_map(["letter"], operation)
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        (
            serde_json::from_str::<letter_draft::SaveInput>(&intent).unwrap(),
            serde_json::from_str::<Value>(&outcome).unwrap(),
            cv,
            letters,
        )
    };
    let reviews = Reviews::default();
    let files: Vec<_> = originals
        .iter()
        .map(|op| reviews.check(root, op).unwrap().unwrap())
        .collect();
    assert_eq!(files.len(), 2);
    assert_ne!(files[0].file_version_id, files[1].file_version_id);
    assert_eq!(files[0].filename, files[1].filename);
    assert_eq!(files[0].content_digest, files[1].content_digest);
    assert_eq!(
        lookup_in_test(root, &originals[0]).bytes,
        lookup_in_test(root, &originals[1]).bytes
    );
    let exact = save_reply(root, letter.clone());
    assert_eq!(saved_outcome["status"], "saved");
    assert_eq!(
        exact["outcome"]["revision"]["id"],
        saved_outcome["revision"]
    );
    let input = serde_json::to_value(&letter).unwrap();
    assert_eq!(input["anchor"]["vacancy"]["kind"], scope);
    assert_eq!(exact["original"], input["anchor"]["original"]);
    assert_eq!(exact["outcome"]["revision"]["wording"], input["wording"]);
    let check_letter_originals = || {
        for (op, file) in originals.iter().zip(&files) {
            let mut anchor: standalone_letter::ActiveAnchor =
                serde_json::from_value(input["anchor"].clone()).unwrap();
            anchor.original = op.clone();
            let goal = Uuid::parse_str(&anchor.selection.goal_id).unwrap();
            let history = standalone_letter::read_history(
                root,
                standalone_letter::HistoryAnchor {
                    goal,
                    original: op.clone(),
                },
            )
            .unwrap();
            assert_eq!(history.operation, *op);
            assert_eq!(history.document.as_ref(), Some(file));
            let active =
                serde_json::to_value(standalone_letter::read_active(root, anchor).unwrap())
                    .unwrap();
            assert_eq!(active["status"], "editable");
            assert_eq!(active["original"]["operation"], json!(op));
            assert_eq!(active["original"]["document"], json!(file));
            if active["original"]["operation"] == exact["original"] {
                assert_eq!(active["draftRevision"], exact["outcome"]["revision"]);
            } else {
                assert!(active["draftRevision"].is_null());
            }
        }
    };
    check_letter_originals();
    let cv = reviews.present(root, &original_cv).unwrap();
    let current = selected(root, &cv);
    let change = prepared_wording(
        root,
        &current,
        "A verified CV passage after older letter custody.",
    );
    let before = store_bytes(root);
    let admitted = wording::stage(root, approved_wording(&change)).unwrap();
    assert_eq!(admitted.outcome, wording::Outcome::Pending);
    assert_eq!(catalogue(root), Catalogue::Authored);
    assert_eq!(storage_counts(root), (1, 1, 1));
    let after = store_bytes(root);
    assert_eq!(save_reply(root, letter), exact);
    assert_eq!(
        wording::stage(root, approved_wording(&change)).unwrap(),
        admitted
    );
    check_letter_originals();
    assert!(
        store_bytes(root) == after,
        "exact replay changed the upgraded letter profile"
    );
    unchanged_adjacent(&before, root);
    assert!(
        store_bytes(&predecessor) == frozen,
        "the native letter predecessor profile changed"
    );
    println!(
        "Earlier letter writer ({scope}): saved revision {} retained on original {}; equal-byte versions {} and {} kept their distinct originals",
        saved_outcome["revision"],
        exact["original"]["operationId"],
        files[0].file_version_id,
        files[1].file_version_id,
    );
}

#[test]
#[ignore = "needs the exact earlier CV and letter verification executables"]
fn earlier_native_executables_seed_both_v3_lineages_for_the_combined_upgrade() {
    tauri::async_runtime::block_on(upgrade_historical_cv_wording(false));
    upgrade_historical_letter_draft("panta");
}

#[test]
#[ignore = "needs the exact earlier CV and letter verification executables"]
fn retained_panta_cv_and_campaign_letter_keep_their_predecessor_history_through_upgrade() {
    tauri::async_runtime::block_on(upgrade_historical_cv_wording(true));
    upgrade_historical_letter_draft("campaign");
}

#[path = "historical_letter_migration_tests.rs"]
mod historical_letter_migration;

#[path = "legacy_materials_migration_tests.rs"]
mod legacy_materials_migration;

#[path = "historical_cv_order_migration_tests.rs"]
mod historical_cv_order_migration;

#[path = "authored_letter_file_claim_tests.rs"]
pub(super) mod authored_letter_file_claims;

#[cfg(unix)]
#[path = "inspection_order_tests.rs"]
pub(super) mod profile_order;
