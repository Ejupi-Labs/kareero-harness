//! Drafts use the shipping IPC command while the enrolled fixture owns the
//! original company. The cold child receives a content digest only.
use super::*;
use crate::career_documents::{DocumentStore, inspect};
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

const FIRST: &str = "  I would like to contribute.\n<Original example>  ";
const SECOND: &str = "A second local introduction.\nAnother line.";

struct Composer<'a> {
    main: &'a WebviewWindow<MockRuntime>,
    key: EvidenceKey,
}

impl Composer<'_> {
    fn invoke(&self, operation: &str, extra: Value) -> Value {
        let mut input = json!({
            "operation":operation, "entry":self.key.entry, "evidence":self.key.evidence,
        });
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        native_reply(self.main, DRAFT_COMMAND, input)
    }

    fn prepare(&self) -> Value {
        self.invoke("prepare", json!({}))
    }

    fn history(&self) -> Value {
        self.invoke("history", json!({"before":null}))
    }

    fn save_or_check(&self, operation: &str, offer: &Value, document: &Value, text: &str) -> Value {
        self.invoke(operation, json!({
            "requestId":offer["requestId"], "fileVersionId":document["fileVersionId"], "introduction":text,
        }))
    }
}

fn imported_cv(store: &DocumentStore, contents: &[u8]) -> Value {
    let inspected = inspect("Synthetic CV.pdf", contents.to_vec()).unwrap();
    let attributed = inspected.metadata();
    let saved = store
        .import(
            &inspected,
            &attributed.token,
            &attributed.content_digest,
            "document",
            None,
            &Uuid::new_v4().to_string(),
        )
        .unwrap();
    json!({
        "fileVersionId":saved.file_version_id, "filename":saved.filename,
        "format":saved.format, "contentDigest":saved.content_digest,
    })
}

fn ready(offer: &Value, head: u32, chosen: &[Value; 2]) {
    assert!(
        offer["status"] == "ready",
        "the original draft owner did not offer preparation"
    );
    assert!(offer["head"] == head && offer.as_object().unwrap().len() == 4);
    assert!(Uuid::parse_str(offer["requestId"].as_str().unwrap()).is_ok_and(|id| !id.is_nil()));
    let choices = offer["documents"].as_array().unwrap();
    assert!(choices.len() == 2 && chosen.iter().all(|version| choices.contains(version)));
}

fn saved(reply: &Value, revision: u32) -> i64 {
    assert!(
        reply["status"] == "saved" && reply["revision"] == revision,
        "the frozen draft was not recovered"
    );
    let at = reply["savedAt"].as_i64().unwrap();
    assert!(at > 0);
    at
}

fn historical(row: &Value, revision: u32, at: i64, document: &Value, introduction: &str) {
    assert_eq!(row.as_object().unwrap().len(), 5);
    assert!(row["revision"] == revision && row["savedAt"] == at);
    assert!(row["document"] == *document && row["introduction"] == introduction);
    let source = &row["source"];
    assert_eq!(source.as_object().unwrap().len(), 10);
    assert_eq!(source["channel"].as_object().unwrap().len(), 4);
    assert!(
        source["officialDomain"] == "alder.example"
            && source["sourceUrl"] == "https://alder.example/works"
            && source["observedAt"] == 1_700_000_000
            && source["channel"]["destination"] == "jobs@alder.example"
            && source["channel"]["scope"] == "Unsolicited applications"
            && source["channel"]["instructions"] == "Send your CV to jobs@alder.example."
            && source["channel"]["excerpt"]
                == "We welcome unsolicited applications. Send your CV to jobs@alder.example."
    );
}

fn page(value: &Value, count: usize) -> &[Value] {
    assert!(value["status"] == "history" && value["more"].is_null());
    assert_eq!(value.as_object().unwrap().len(), 3);
    let rows = value["drafts"].as_array().unwrap();
    assert_eq!(rows.len(), count);
    rows
}

fn digest(history: &Value) -> [u8; 32] {
    Sha256::digest(serde_json::to_vec(history).unwrap()).into()
}

pub(super) fn record<T: Eq>(
    main: &WebviewWindow<MockRuntime>,
    profile: &Path,
    policy_owner: &Path,
    employer: Uuid,
    namesake: Uuid,
    choose: &impl Fn(Uuid) -> EvidenceKey,
    snapshot: &impl Fn(bool) -> T,
) -> [u8; 32] {
    let store = DocumentStore::new(profile);
    let versions = [
        imported_cv(&store, b"%PDF-1.7\nSynthetic earlier CV"),
        imported_cv(&store, b"%PDF-1.7\nSynthetic later CV"),
    ];
    assert!(
        versions[0]["filename"] == versions[1]["filename"]
            && versions[0]["fileVersionId"] != versions[1]["fileVersionId"]
            && versions[0]["contentDigest"] != versions[1]["contentDigest"]
    );

    // Hide the independently issued unused policy witness only for this
    // disposable probe. Native must hold instead of inventing an empty policy.
    let hidden = policy_owner.with_file_name("withheld-synthetic-exclusion-owner");
    assert!(!hidden.exists());
    fs::rename(policy_owner, &hidden).unwrap();
    let withheld = snapshot(true);
    let blocked = Composer {
        main,
        key: choose(employer),
    }
    .prepare();
    let stayed_passive = withheld == snapshot(true);
    fs::rename(&hidden, policy_owner).unwrap();
    assert!(
        blocked["status"] == "policy_unavailable" && stayed_passive,
        "a missing policy failed to hold preparation"
    );

    let unaffected = snapshot(false);
    let before = snapshot(true);
    let first = Composer {
        main,
        key: choose(employer),
    };
    page(&first.history(), 0);
    let stale = first.prepare();
    let original = first.prepare();
    ready(&stale, 0, &versions);
    ready(&original, 0, &versions);
    assert!(stale["requestId"] != original["requestId"]);
    assert!(
        first
            .invoke(
                "save",
                json!({
                    "requestId":original["requestId"], "fileVersionId":versions[0]["fileVersionId"],
                    "introduction":FIRST, "destination":"not-the-original.invalid",
                })
            )
            .is_null()
    );
    assert!(first.save_or_check("save", &stale, &versions[0], FIRST)["status"] == "stale");
    assert!(
        before == snapshot(true),
        "a preview or retired review wrote native data"
    );

    // Discard the acknowledgement. The original intent must recover via Check.
    let _ = first.save_or_check("save", &original, &versions[0], FIRST);
    let after_save = snapshot(true);
    assert!(before != after_save && unaffected == snapshot(false));
    assert!(
        first.save_or_check("check", &original, &versions[1], FIRST)["status"] == "unconfirmed"
    );
    assert!(
        first.save_or_check("check", &original, &versions[0], SECOND)["status"] == "unconfirmed"
    );
    let first_saved = first.save_or_check("check", &original, &versions[0], FIRST);
    let first_at = saved(&first_saved, 1);
    assert!(first.save_or_check("save", &original, &versions[0], FIRST)["status"] == "unconfirmed");
    let first_page = first.history();
    historical(&page(&first_page, 1)[0], 1, first_at, &versions[0], FIRST);
    assert!(
        after_save == snapshot(true),
        "Check or a repeat Save altered the original"
    );

    let second = Composer {
        main,
        key: choose(employer),
    };
    let later = second.prepare();
    ready(&later, 1, &versions);
    let result = second.save_or_check("save", &later, &versions[1], SECOND);
    let later_at = saved(&result, 2);
    let two = second.history();
    let rows = page(&two, 2);
    historical(&rows[0], 2, later_at, &versions[1], SECOND);
    assert!(rows[1] == first_page["drafts"][0]);

    let other = Composer {
        main,
        key: choose(namesake),
    };
    assert!(second.history().is_null());
    assert!(other.prepare()["status"] == "no_channel");
    page(&other.history(), 0);
    assert!(
        unaffected == snapshot(false),
        "draft work changed an object outside the Company Shelf pair"
    );
    digest(&two)
}

pub(super) fn assert_excluded(main: &WebviewWindow<MockRuntime>, key: EvidenceKey) {
    let selected = Composer { main, key };
    assert!(selected.prepare()["status"] == "excluded");
    page(&selected.history(), 2);
}

pub(super) fn read_cold(
    entries: &Entries,
    main: &WebviewWindow<MockRuntime>,
    caller: &Caller,
    key: EvidenceKey,
    namesake: Uuid,
    expected: [u8; 32],
) {
    let selected = Composer { main, key };
    assert!(selected.prepare()["status"] == "unverified");
    let history = selected.history();
    page(&history, 2);
    assert!(
        digest(&history) == expected,
        "the cold draft history changed its original source, file, or text"
    );
    let other = entries
        .select_company_detail(
            caller,
            Selected {
                entry: key.entry,
                company: namesake,
            },
        )
        .unwrap();
    entries.read_current_company(main, other).unwrap();
    page(&Composer { main, key: other }.history(), 0);
    assert!(selected.history().is_null());
}

impl Entries {
    /// Reopen the ordinary company note and history commands under a fresh
    /// goal child. The observer retains no editor or renderer selector.
    pub(crate) fn read_installed_company_drafts(
        profile: &Path,
        issuer: &dyn ApplicantAuthority,
        goal: Uuid,
        follows: [FollowReceipt; 2],
    ) -> [Value; 2] {
        let (_app, entries, main, caller) = employer_window(profile);
        let parent = enter(&entries, &caller, issuer, goal);
        let entry = entries
            .change_feature(
                &caller,
                parent,
                SavedGoalFeature::FollowedCompanies,
                false,
                issuer,
            )
            .expect("open the original followed company child");
        let shelf = native_reply(
            &main,
            "read_followed_companies_shelf",
            json!({"entry":entry}),
        );
        assert!(
            shelf["status"] == "available",
            "read the original company shelf"
        );
        let [first, second] = shelf["companies"].as_array().unwrap().as_slice() else {
            panic!("expected exactly the two original companies");
        };
        let subjects = [first, second].map(|row| resolve_company(&entries, &caller, entry, row));
        follows.map(|receipt| {
            let identity = FollowIdentity::from(receipt);
            let subject = subjects.iter().find(|row| row.original == identity)
                .expect("bind the original company, association and observation");
            let key = entries.select_company_detail(&caller, Selected { entry, company: subject.handle })
                .expect("select the original company");
            let detail = entries.read_current_company(&main, key).expect("read saved company evidence");
            let detail = serde_json::to_value(detail).expect("project saved company evidence");
            assert!(detail["checkStatus"] == "confirmed" && detail["history"] == json!([])
                && detail["more"].is_null() && detail["current"] == detail["original"],
                "the verified current observation must remain the original");
            let note = native_reply(&main, COMPANY_NOTE, json!({"entry":entry, "evidence":key.evidence,
                                                                 "action":"open-company"}));
            assert!(note["status"] == "ready" && note.as_object().is_some_and(|body| body.len() == 3)
                && note.get("text").is_some(), "read only the original company note");
            let history = Composer { main: &main, key }.history();
            assert!(history["status"] == "history" && history["more"].is_null()
                && history.as_object().is_some_and(|body| body.len() == 3), "read only that company's complete history");
            json!({"reason":detail["reason"], "source":detail["current"], "note":note["text"], "drafts":history["drafts"]})
        })
    }
}
