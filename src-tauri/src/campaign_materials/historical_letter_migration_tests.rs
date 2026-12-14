//! Current native migration and fresh-process replay of closed historical letter profiles.
use super::*;
use crate::campaign_materials::FILE;
use std::path::PathBuf;

const LETTER_PREDECESSOR_TABLES: &[&str] = &[
    "material_reviews",
    "cv_drafts",
    "cv_draft_revisions",
    "cv_order_saves",
    "cv_draft_file_claims",
    "letter_draft_revisions",
    "letter_draft_saves",
];

#[derive(Clone, Copy)]
enum HistoricalAuthority {
    Current,
    Expired,
}

struct HistoricalProfile {
    original: PathBuf,
    work: PathBuf,
    history: Value,
    receipts_key: &'static str,
}

impl HistoricalProfile {
    fn open() -> Self {
        let source = PathBuf::from(std::env::var_os("KAREERO_HISTORICAL_LETTER_CASE").unwrap());
        let profile = std::env::var("KAREERO_HISTORICAL_LETTER_PROFILE").unwrap();
        let receipts_key = match profile.as_str() {
            "original-profile" => "originalReceipts",
            "profile" => "closedReceipts",
            _ => panic!("unknown historical letter profile"),
        };
        Self {
            original: source.join(profile),
            work: PathBuf::from(std::env::var_os("KAREERO_MATERIALS_MIGRATION_OUTPUT").unwrap()),
            history: read_json(&source.join("native-history.json")),
            receipts_key,
        }
    }

    fn receipts(&self) -> &[Value] {
        self.history[self.receipts_key].as_array().unwrap()
    }

    fn writable_copy(&self) -> PathBuf {
        let original = store_bytes(&self.original);
        let root = self.work.join("profile");
        fs::create_dir(&root).unwrap();
        for (name, bytes) in &original {
            fs::write(root.join(name), bytes).unwrap();
        }
        assert!(store_bytes(&root) == original);
        root
    }

    fn assert_letter_replay(&self, root: &Path, authority: HistoricalAuthority) {
        let before = store_bytes(root);
        for record in self.receipts() {
            let input = serde_json::from_value(record["input"].clone()).unwrap();
            assert_eq!(save_reply(root, input), record["reply"]);
        }
        let originals = self.history["originals"].as_array().unwrap();
        assert_eq!(originals.len(), 2);
        let mut bytes = Vec::new();
        for entry in originals {
            let anchor: standalone_letter::ActiveAnchor =
                serde_json::from_value(entry["anchor"].clone()).unwrap();
            let original = anchor.original.clone();
            let goal = Uuid::parse_str(&anchor.selection.goal_id).unwrap();
            let active = standalone_letter::read_active(root, anchor).unwrap();
            let history = standalone_letter::read_history(
                root,
                standalone_letter::HistoryAnchor {
                    goal,
                    original: original.clone(),
                },
            )
            .unwrap();
            let document = Reviews::default().check(root, &original).unwrap().unwrap();
            assert_eq!(json!(document), entry["document"]);
            let expected = match authority {
                HistoricalAuthority::Current => entry["active"].clone(),
                HistoricalAuthority::Expired => json!({
                    "status": "held", "original": entry["history"], "reason": "stale_revision",
                }),
            };
            assert_eq!(json!(active), expected);
            let archived_head = letter_draft::head(root, &original).unwrap();
            assert_eq!(json!(archived_head), entry["active"]["draftRevision"]);
            assert_eq!(json!(history), entry["history"]);
            bytes.push(lookup_in_test(root, &original).bytes);
        }
        assert!(!bytes[0].is_empty() && bytes[0] == bytes[1]);
        assert_ne!(
            originals[0]["anchor"]["original"],
            originals[1]["anchor"]["original"]
        );
        assert_ne!(
            originals[0]["document"]["fileVersionId"],
            originals[1]["document"]["fileVersionId"]
        );
        assert_eq!(
            originals[0]["document"]["filename"],
            originals[1]["document"]["filename"]
        );
        assert!(
            store_bytes(root) == before,
            "letter replay or custody read changed the closed profile"
        );
    }

    fn cv_draft_before_admission(&self, root: &Path) -> DraftView {
        let cv_operation: Operation =
            serde_json::from_value(self.history["cvOperation"].clone()).unwrap();
        let before = store_bytes(root);
        let before_rows = predecessor_rows(root, LETTER_PREDECESSOR_TABLES);
        let review = Reviews::default().present(root, &cv_operation).unwrap();
        let context = DraftScope::from_material(&review.draft).unwrap().context;
        let existing = read_draft(
            root,
            ReadInput {
                context,
                draft_id: None,
                review: Some(cv_operation.clone()),
            },
        )
        .unwrap();
        assert!(
            store_bytes(root) == before,
            "CV presentation or lookup changed the predecessor"
        );
        if !self.history["cvDraft"].is_null() {
            let retained = existing.expect("retained historical CV draft");
            assert_eq!(retained.root, cv_operation);
            assert_eq!(json!(retained), self.history["cvDraft"]);
            return retained;
        }
        assert!(existing.is_none());
        assert_eq!(self.history["route"], "panta");
        assert_eq!(self.receipts().len(), 1);
        assert_eq!(self.receipts()[0]["reply"]["outcome"]["status"], "pending");
        assert!(before_rows["letter_draft_revisions"].is_empty());
        assert!(
            before_rows["cv_drafts"].is_empty() && before_rows["cv_draft_revisions"].is_empty()
        );

        // The user takes over an existing reviewed CV through the ordinary native route.
        // Its first draft and revision are separate from the later authored-wording admission.
        let draft = selected(root, &review);
        assert_eq!(draft.root, cv_operation);
        assert_eq!(draft.head.operation, cv_operation);
        assert!(draft.head.parent.is_none());
        assert_eq!(catalogue(root), Catalogue::LetterDraft);
        let after_rows = predecessor_rows(root, LETTER_PREDECESSOR_TABLES);
        for &table in LETTER_PREDECESSOR_TABLES {
            if matches!(table, "cv_drafts" | "cv_draft_revisions") {
                assert_eq!(after_rows[table].len(), 1);
            } else {
                assert!(
                    after_rows[table] == before_rows[table],
                    "CV takeover changed {table}"
                );
            }
        }
        unchanged_adjacent(&before, root);
        self.assert_letter_replay(root, HistoricalAuthority::Current);
        draft
    }
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn write_json(path: &Path, value: &Value) {
    fs::write(path, serde_json::to_vec_pretty(value).unwrap()).unwrap();
}

#[test]
#[ignore = "requires a sealed predecessor profile, native history and a fresh output directory"]
fn first_authored_cv_admission_preserves_each_historical_letter_result_and_file() {
    let fixture = HistoricalProfile::open();
    let original_bytes = store_bytes(&fixture.original);
    let root = fixture.writable_copy();
    assert_eq!(catalogue(&root), Catalogue::LetterDraft);
    fixture.assert_letter_replay(&root, HistoricalAuthority::Current);
    let draft = fixture.cv_draft_before_admission(&root);
    let prior = store_bytes(&root);
    let rows = predecessor_rows(&root, LETTER_PREDECESSOR_TABLES);
    fs::copy(root.join(FILE), fixture.work.join("before-stage.sqlite3")).unwrap();
    let review = prepared_wording(
        &root,
        &draft,
        "Verified each delivery against the incoming inventory.",
    );
    let input = approved_wording(&review);
    let key = wording_key(&review);
    assert!(wording::check(&root, &key).unwrap().is_none());
    assert!(
        wording::latest(&root, draft.binding.clone())
            .unwrap()
            .is_none()
    );
    assert_eq!(catalogue(&root), Catalogue::LetterDraft);
    assert!(
        store_bytes(&root) == prior,
        "preparing the reviewed wording changed the old catalogue"
    );

    let witnessed_expiry = Rc::new(Cell::new(None));
    let observed = witnessed_expiry.clone();
    let request_id = key.request_id;
    observe_next_commit(&root, move |db, expires_at| {
        assert_eq!(storage_schema::recognize(db).unwrap(), Catalogue::Authored);
        let (stored_request, outcome): (String, String) = db
            .query_row("SELECT request, outcome FROM cv_wording_saves", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(stored_request, request_id.to_string());
        assert_eq!(
            serde_json::from_str::<Value>(&outcome).unwrap()["state"],
            "pending"
        );
        observed.set(Some(expires_at));
    });
    let admitted = wording::stage(&root, input.clone()).unwrap();
    let expiry = witnessed_expiry
        .get()
        .expect("observed the real Stage writer before its authority fence");
    assert_eq!(admitted.outcome, wording::Outcome::Pending);
    assert_eq!(catalogue(&root), Catalogue::Authored);
    let expected_revisions = rows["letter_draft_revisions"].len() as i64;
    assert_eq!(
        storage_counts(&root),
        (1, fixture.receipts().len() as i64, expected_revisions)
    );
    assert!(
        predecessor_rows(&root, LETTER_PREDECESSOR_TABLES) == rows,
        "CV Stage changed historical rows"
    );
    unchanged_adjacent(&prior, &root);
    fixture.assert_letter_replay(&root, HistoricalAuthority::Current);
    let after = store_bytes(&root);
    assert_eq!(wording::stage(&root, input.clone()).unwrap(), admitted);
    assert_eq!(
        wording::check(&root, &key).unwrap().as_ref(),
        Some(&admitted)
    );
    assert!(
        store_bytes(&root) == after,
        "exact CV replay changed the admitted profile"
    );
    assert!(store_bytes(&fixture.original) == original_bytes);

    write_json(
        &fixture.work.join("admission.json"),
        &json!({
            "processId": std::process::id(), "route": fixture.history["route"],
            "takeoverBeforeStage": fixture.history["cvDraft"].is_null(), "stageAuthorityExpiresAt": expiry,
            "draftBeforeStage": draft, "approved": input, "key": key, "receipt": admitted,
            "letterRequests": fixture.receipts().iter().map(|r| &r["reply"]["requestId"]).collect::<Vec<_>>(),
        }),
    );
}

#[test]
#[ignore = "requires the closed upgraded profile and original native evidence"]
fn a_fresh_process_reopens_the_exact_cv_admission_and_all_earlier_letter_results() {
    let fixture = HistoricalProfile::open();
    let root = fixture.work.join("profile");
    let admission = read_json(&fixture.work.join("admission.json"));
    let frozen = store_bytes(&root);
    assert_eq!(catalogue(&root), Catalogue::Authored);
    fixture.assert_letter_replay(&root, HistoricalAuthority::Current);
    let key: wording::ReceiptInput = serde_json::from_value(admission["key"].clone()).unwrap();
    let input = serde_json::from_value(admission["approved"].clone()).unwrap();
    let exact = wording::check(&root, &key).unwrap().unwrap();
    assert_eq!(json!(exact), admission["receipt"]);
    assert_eq!(
        wording::latest(&root, key.binding.clone())
            .unwrap()
            .as_ref(),
        Some(&exact)
    );
    assert_eq!(wording::stage(&root, input).unwrap(), exact);
    let draft = read_draft(
        &root,
        ReadInput {
            context: key.binding.scope.context,
            draft_id: Some(key.binding.draft_id),
            review: None,
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(json!(draft), admission["draftBeforeStage"]);
    assert!(
        store_bytes(&root) == frozen,
        "cold native replay changed the upgraded profile"
    );
    write_json(
        &fixture.work.join("cold.json"),
        &json!({
            "processId": std::process::id(), "writerProcessId": admission["processId"],
            "letterRequests": fixture.receipts().iter().map(|r| &r["reply"]["requestId"]).collect::<Vec<_>>(),
            "exactCVReceipt": exact, "originalDocuments": fixture.history["originals"],
        }),
    );
}

#[test]
#[ignore = "requires a closed historical profile past its accepted native adoption cutoff"]
fn expired_adoption_holds_new_cv_work_and_preserves_every_original_letter_receipt() {
    let fixture = HistoricalProfile::open();
    let root = fixture.writable_copy();
    let frozen = store_bytes(&root);
    assert_eq!(catalogue(&root), Catalogue::LetterDraft);
    fixture.assert_letter_replay(&root, HistoricalAuthority::Expired);

    let operation: Operation =
        serde_json::from_value(fixture.history["cvOperation"].clone()).unwrap();
    let retained = lookup_in_test(&root, &operation);
    let context = DraftScope::from_material(&retained.draft).unwrap().context;
    let existing = read_draft(
        &root,
        ReadInput {
            context: context.clone(),
            draft_id: None,
            review: Some(operation.clone()),
        },
    )
    .unwrap();
    let refusal = match existing {
        Some(view) => {
            assert_eq!(json!(view), fixture.history["cvDraft"]);
            let mut input = wording_input(&view, "Reviewed the incoming inventory.");
            input.target.emitted_ordinal = 1;
            assert!(matches!(
                wording::review(&root, input),
                Err(Error::StaleEvidence)
            ));
            "wording_review"
        }
        None => {
            assert!(fixture.history["cvDraft"].is_null());
            assert!(matches!(
                take_over(
                    &root,
                    TakeOverInput {
                        context,
                        review: operation
                    }
                ),
                Err(Error::StaleEvidence)
            ));
            "cv_takeover"
        }
    };
    assert_eq!(catalogue(&root), Catalogue::LetterDraft);
    assert!(
        store_bytes(&root) == frozen,
        "historical readback or refused CV action changed the expired profile"
    );
    assert!(store_bytes(&fixture.original) == frozen);
    write_json(
        &fixture.work.join("expired-readback.json"),
        &json!({
            "processId": std::process::id(), "at": crate::campaign::now(), "route": fixture.history["route"],
            "letterStatus": "held", "letterReason": "stale_revision", "cvRefusal": refusal, "cvReason": "stale_evidence",
            "requests": fixture.receipts().iter().map(|r| &r["reply"]["requestId"]).collect::<Vec<_>>(),
            "documents": fixture.history["originals"].as_array().unwrap().iter().map(|r| &r["document"]).collect::<Vec<_>>(),
        }),
    );
}
