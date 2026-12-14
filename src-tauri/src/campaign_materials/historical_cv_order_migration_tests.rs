//! Exercise independent first CV and letter admissions against a complete native v2 history.
use super::*;
include!("historical_order_readback.rs");

const V2_TABLES: &[&str] = &[
    "material_reviews",
    "cv_drafts",
    "cv_draft_revisions",
    "cv_order_saves",
    "cv_draft_file_claims",
];

fn retained_letter_anchor(native: &NativeValue) -> standalone_letter::ActiveAnchor {
    let request = &native["letter"]["draft"]["request"];
    serde_json::from_value(json!({
        "vacancy": {"kind": "campaign", "campaignId": request["campaignId"]},
        "assessment": request["assessmentId"], "selection": request["selection"], "original": native["letter"]["operation"],
    })).unwrap()
}

fn assert_letter_read(root: &Path, native: &NativeValue, revision: Option<&NativeValue>) {
    let anchor = retained_letter_anchor(native);
    let goal = Uuid::parse_str(&anchor.selection.goal_id).unwrap();
    let history = json!(
        standalone_letter::read_history(
            root,
            standalone_letter::HistoryAnchor {
                goal,
                original: anchor.original.clone(),
            }
        )
        .unwrap()
    );
    let active = json!(standalone_letter::read_active(root, anchor).unwrap());
    assert_eq!(active["status"], "editable");
    assert_eq!(active["original"], history);
    for field in ["operation", "draft", "contentDigest", "state", "document"] {
        assert_eq!(history[field], native["letter"][field]);
    }
    assert_eq!(history["letterFileCustody"]["status"], "verified");
    assert_eq!(
        &active["draftRevision"],
        revision.unwrap_or(&NativeValue::Null)
    );
}

fn assert_migrated_history(root: &Path, old: &NativeValue, new: &NativeValue) {
    let before = store_bytes(root);
    assert_eq!(catalogue(root), Catalogue::Authored);
    assert_original_order_history(root, old);
    match new["kind"].as_str().unwrap() {
        "letter" => {
            assert_eq!(storage_counts(root), (0, 1, 1));
            let exact = save_reply(root, serde_json::from_value(new["input"].clone()).unwrap());
            assert_eq!(exact, new["reply"]);
            assert_letter_read(root, old, Some(&exact["outcome"]["revision"]));
        }
        "cv" => {
            assert_eq!(storage_counts(root), (1, 0, 0));
            let key: wording::ReceiptInput = serde_json::from_value(new["key"].clone()).unwrap();
            let exact = wording::check(root, &key).unwrap().unwrap();
            assert_eq!(
                wording::latest(root, key.binding.clone()).unwrap().as_ref(),
                Some(&exact)
            );
            assert_eq!(json!(exact), new["reply"]);
            let approved = serde_json::from_value(new["input"].clone()).unwrap();
            assert_eq!(wording::stage(root, approved).unwrap(), exact);
            assert_letter_read(root, old, None);
        }
        _ => panic!("unknown authored admission"),
    }
    assert!(
        store_bytes(root) == before,
        "cold or exact requests changed the upgraded profile"
    );
}

#[test]
#[ignore = "requires a closed genuine v2 CV-order profile and a disposable copy"]
fn first_authored_admission_preserves_earlier_orders_file_claims_and_packet() {
    let (root, output) = order_fixture_paths();
    let native = order_fixture_record();
    let before = store_bytes(&root);
    assert_eq!(catalogue(&root), Catalogue::CvDraft);
    assert_eq!(material_counts(&root), (4, 3, 2));
    let old_rows = predecessor_rows(&root, V2_TABLES);
    let draft = assert_original_order_history(&root, &native);
    assert_letter_read(&root, &native, None);
    assert!(
        store_bytes(&root) == before,
        "reading the predecessor changed its files"
    );
    let action = std::env::var("KAREERO_ORDER_FIXTURE_ADMISSION").unwrap();
    let admitted = match action.as_str() {
        "letter" => {
            let input = letter_request(
                retained_letter_anchor(&native),
                None,
                letter_wording(
                    "I checked each outgoing shipment.",
                    "I enjoy precise work.",
                    "",
                ),
            );
            let pending_observed = Cell::new(false);
            let result = letter_draft::save_at_admission(
                &root,
                input.clone(),
                || {
                    assert_eq!(catalogue(&root), Catalogue::Authored);
                    assert_eq!(storage_counts(&root), (0, 1, 0));
                    let pending = save_reply(&root, input.clone());
                    assert_eq!(pending["outcome"]["status"], "pending");
                    assert_eq!(pending["original"], native["letter"]["operation"]);
                    pending_observed.set(true);
                },
                crate::campaign::now,
            )
            .unwrap();
            assert!(pending_observed.get());
            let exact = json!(result);
            assert_eq!(exact["outcome"]["status"], "saved");
            assert_eq!(exact["original"], native["letter"]["operation"]);
            json!({"kind": action, "input": input, "reply": exact, "pendingObserved": true})
        }
        "cv" => {
            let review = prepared_wording(
                &root,
                &draft,
                "Counted the cartons against the dispatch list.",
            );
            let key = wording_key(&review);
            let input = approved_wording(&review);
            assert!(wording::check(&root, &key).unwrap().is_none());
            assert_eq!(catalogue(&root), Catalogue::CvDraft);
            assert!(
                store_bytes(&root) == before,
                "preparing CV wording changed the v2 profile"
            );
            let reply = wording::stage(&root, input.clone()).unwrap();
            assert_eq!(reply.outcome, wording::Outcome::Pending);
            assert_eq!(reply.wording.request.parent, draft.head.operation);
            json!({"kind": action, "input": input, "key": key, "reply": reply})
        }
        _ => panic!("unknown authored admission"),
    };
    assert!(
        predecessor_rows(&root, V2_TABLES) == old_rows,
        "authored admission changed earlier v2 rows"
    );
    unchanged_adjacent(&before, &root);
    assert_migrated_history(&root, &native, &admitted);
    fs::write(
        output.join("admission.json"),
        json!({"processId": std::process::id(), "admitted": admitted}).to_string(),
    )
    .unwrap();
}

#[test]
#[ignore = "requires the closed result of one v2 authored migration"]
fn a_fresh_process_reopens_the_original_v2_history_and_only_its_new_admission() {
    let (root, output) = order_fixture_paths();
    let native = order_fixture_record();
    let writer: NativeValue =
        serde_json::from_slice(&fs::read(output.join("admission.json")).unwrap()).unwrap();
    assert_migrated_history(&root, &native, &writer["admitted"]);
    fs::write(output.join("cold.json"), json!({
        "processId": std::process::id(), "admitted": writer["admitted"], "packet": native["packet"]["operation"],
        "issuedVersion": native["olderFile"]["saved"]["document"]["fileVersionId"],
        "pendingFile": native["pendingFile"]["input"]["revision"],
    }).to_string()).unwrap();
}
