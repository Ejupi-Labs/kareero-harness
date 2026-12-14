//! Exercise the first authored letter request on a genuine, unmodified v1 Materials profile.
use super::*;
use std::path::PathBuf;

struct LegacyProfile {
    root: PathBuf,
    output: PathBuf,
    native: Value,
}

impl LegacyProfile {
    fn open() -> Self {
        let output = PathBuf::from(std::env::var_os("KAREERO_LEGACY_WORK").unwrap());
        let evidence = PathBuf::from(std::env::var_os("KAREERO_LEGACY_RECEIPT").unwrap());
        let native = serde_json::from_slice(&fs::read(evidence).unwrap()).unwrap();
        Self {
            root: output.join("profile"),
            output,
            native,
        }
    }

    fn letter_anchor(&self) -> standalone_letter::ActiveAnchor {
        serde_json::from_value(json!({
            "vacancy": {"kind": "panta", "pantaContextId": self.native["pantaContext"]},
            "assessment": self.native["assessment"], "selection": self.native["selection"],
            "original": self.native["letter"],
        }))
        .unwrap()
    }

    fn assert_native_custody(&self, draft_revision: Option<&Value>) {
        let before = store_bytes(&self.root);
        let cv: Operation = serde_json::from_value(self.native["cv"].clone()).unwrap();
        let letter: Operation = serde_json::from_value(self.native["letter"].clone()).unwrap();
        let goal = serde_json::from_value(self.native["goal"].clone()).unwrap();
        let reviews = Reviews::default();
        for (original, retained) in [
            (&cv, &self.native["cvHistory"]),
            (&letter, &self.native["letterHistory"]),
        ] {
            let history = reviews
                .list_goal(&self.root, goal, None, Some(original.operation_id))
                .unwrap();
            assert_eq!(history.reviews.len(), 1);
            let actual = json!(history.reviews[0]);
            for key in ["operation", "draft", "state", "contentDigest", "document"] {
                assert_eq!(actual[key], retained[key], "changed original {key}");
            }
        }
        let issued = reviews.check(&self.root, &cv).unwrap().unwrap();
        assert_eq!(json!(issued), self.native["file"]);
        let crate::campaign_materials::Origin::Generated { review } =
            crate::campaign_materials::document_origin(
                &self.root,
                &issued.file_version_id,
                &issued.content_digest,
            )
            .unwrap()
        else {
            panic!("expected the original legacy Generated CV");
        };
        assert_eq!(review.operation, cv);
        assert_eq!(review.document.as_ref(), Some(&issued));
        let member = crate::career_documents::DocumentMember {
            file_version_id: issued.file_version_id,
            content_digest: issued.content_digest,
            filename: issued.filename,
        };
        let persisted = crate::career_documents::DocumentStore::new(&self.root)
            .read_verified_members(&[member])
            .unwrap();
        assert_eq!(persisted.len(), 1);
        let retained = crate::campaign_materials::lookup(&self.root, &cv)
            .unwrap()
            .unwrap();
        assert!(persisted[0].bytes == retained.bytes);

        assert!(reviews.check(&self.root, &letter).unwrap().is_none());
        let standalone = standalone_letter::read_history(
            &self.root,
            standalone_letter::HistoryAnchor {
                goal,
                original: letter.clone(),
            },
        )
        .unwrap();
        let history = json!(standalone);
        assert_eq!(history["operation"], self.native["letter"]);
        assert_eq!(history["draft"], self.native["letterHistory"]["draft"]);
        assert_eq!(history["state"], "save_pending");
        assert_eq!(history["letterFileCustody"]["status"], "pending");
        assert!(history["document"].is_null());
        let active =
            json!(standalone_letter::read_active(&self.root, self.letter_anchor()).unwrap());
        assert_eq!(active["status"], "editable");
        assert_eq!(active["original"], history);
        assert_eq!(
            &active["draftRevision"],
            draft_revision.unwrap_or(&Value::Null)
        );

        let context = DraftScope::from_material(&retained.draft).unwrap().context;
        assert!(
            read_draft(
                &self.root,
                ReadInput {
                    context,
                    draft_id: None,
                    review: Some(cv)
                }
            )
            .unwrap()
            .is_none()
        );
        assert!(
            store_bytes(&self.root) == before,
            "passive custody or draft read changed the original file state"
        );
    }

    fn assert_only_letter_admission(&self, revisions: i64) {
        assert_eq!(catalogue(&self.root), Catalogue::Authored);
        assert_eq!(storage_counts(&self.root), (0, 1, revisions));
        let bound = store(&self.root, false).unwrap().unwrap();
        for table in [
            "cv_drafts",
            "cv_draft_revisions",
            "cv_order_saves",
            "cv_draft_file_claims",
        ] {
            let count: i64 = bound
                .db
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(count, 0, "letter admission created {table}");
        }
    }
}

#[test]
#[ignore = "requires a closed legacy profile containing an issued CV and an unimported letter"]
fn first_authored_letter_admission_keeps_legacy_file_custody_and_creates_no_cv_draft() {
    let fixture = LegacyProfile::open();
    let before = store_bytes(&fixture.root);
    assert_eq!(catalogue(&fixture.root), Catalogue::Legacy);
    let rows = predecessor_rows(&fixture.root, &["material_reviews"]);
    assert_eq!(rows["material_reviews"].len(), 2);
    fixture.assert_native_custody(None);
    let input = letter_request(
        fixture.letter_anchor(),
        None,
        letter_wording("I checked each delivery.", "I enjoy precise work.", ""),
    );
    let observed = Cell::new(false);
    let reply = letter_draft::save_at_admission(
        &fixture.root,
        input.clone(),
        || {
            fixture.assert_only_letter_admission(0);
            let pending = save_reply(&fixture.root, input.clone());
            assert_eq!(pending["outcome"]["status"], "pending");
            assert_eq!(pending["original"], fixture.native["letter"]);
            assert_eq!(pending["requestId"], json!(input)["requestId"]);
            observed.set(true);
        },
        crate::campaign::now,
    )
    .unwrap();
    assert!(observed.get());
    fixture.assert_only_letter_admission(1);
    let reply = json!(reply);
    assert_eq!(reply["outcome"]["status"], "saved");
    assert_eq!(reply["original"], fixture.native["letter"]);
    assert_eq!(reply["intended"], json!(input)["wording"]);
    let revision = &reply["outcome"]["revision"];
    assert_eq!(revision["original"], fixture.native["letter"]);
    assert_eq!(revision["ordinal"], 1);
    assert!(revision["parent"].is_null());
    assert!(predecessor_rows(&fixture.root, &["material_reviews"]) == rows);
    unchanged_adjacent(&before, &fixture.root);
    fixture.assert_native_custody(Some(revision));
    let after = store_bytes(&fixture.root);
    assert_eq!(save_reply(&fixture.root, input.clone()), reply);
    assert!(store_bytes(&fixture.root) == after);
    fs::write(fixture.output.join("v4-letter.json"), json!({
        "processId": std::process::id(), "intent": input, "reply": reply, "observedPending": true,
    }).to_string()).unwrap();
}

#[test]
#[ignore = "requires the closed result of the first authored letter admission on legacy Materials"]
fn a_fresh_process_reopens_the_letter_revision_and_both_legacy_originals() {
    let fixture = LegacyProfile::open();
    let expected: Value =
        serde_json::from_slice(&fs::read(fixture.output.join("v4-letter.json")).unwrap()).unwrap();
    let before = store_bytes(&fixture.root);
    fixture.assert_only_letter_admission(1);
    fixture.assert_native_custody(Some(&expected["reply"]["outcome"]["revision"]));
    let input = serde_json::from_value(expected["intent"].clone()).unwrap();
    let exact = save_reply(&fixture.root, input);
    assert_eq!(exact, expected["reply"]);
    assert!(store_bytes(&fixture.root) == before);
    fs::write(fixture.output.join("v4-cold.json"), json!({
        "processId": std::process::id(), "exact": exact, "cv": fixture.native["cv"], "letter": fixture.native["letter"],
    }).to_string()).unwrap();
}
