//! Test the actual registered Direct command on the original archived draft.
use super::*;
use sha2::{Digest, Sha256};

struct HistoryVisit<'a> {
    main: &'a WebviewWindow<MockRuntime>,
    key: EvidenceKey,
}

impl HistoryVisit<'_> {
    fn input(&self, operation: &str, extra: Value) -> Value {
        let mut input = json!({
            "operation":operation, "entry":self.key.entry, "evidence":self.key.evidence,
        });
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        input
    }

    fn call(&self, operation: &str, extra: Value) -> Value {
        native_reply(self.main, APPLICATION_HISTORY, self.input(operation, extra))
    }

    fn read(&self, draft: &Value) -> Value {
        self.call("read", json!({"draft":draft}))
    }

    fn drafts(&self) -> [Value; 2] {
        let history = native_reply(
            self.main,
            DRAFT_COMMAND,
            self.input("history", json!({"before":null})),
        );
        assert_eq!(history["status"], "history");
        assert!(history["more"].is_null());
        let [later, first] = history["drafts"].as_array().unwrap().as_slice() else {
            panic!("expected exactly the two original drafts")
        };
        assert_eq!(first["revision"], 1);
        assert_eq!(later["revision"], 2);
        [first.clone(), later.clone()]
    }
}

fn events(reply: &Value) -> &[Value] {
    assert_eq!(reply["status"], "history");
    assert_eq!(reply.as_object().unwrap().len(), 3);
    assert!(
        reply["requestId"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .is_some_and(|id| id.get_version_num() == 4)
    );
    reply["events"].as_array().unwrap()
}

fn event(reply: &Value, request: &Value, position: u32, kind: &str, date: Value) -> Value {
    assert_eq!(reply["status"], "saved");
    assert_eq!(reply["requestId"], request["requestId"]);
    assert_eq!(reply.as_object().unwrap().len(), 3);
    let value = reply["event"].clone();
    assert_eq!(value.as_object().unwrap().len(), 5);
    assert_eq!(value["position"], position);
    assert_eq!(value["report"], 1);
    assert_eq!(value["kind"], kind);
    assert_eq!(value["date"], date);
    assert!(value["recordedAt"].as_i64().is_some_and(|at| at > 0));
    value
}

fn digest(rows: &[Value]) -> [u8; 32] {
    Sha256::digest(serde_json::to_vec(rows).unwrap()).into()
}

pub(super) fn record<T: Eq>(
    main: &WebviewWindow<MockRuntime>,
    employer: Uuid,
    namesake: Uuid,
    choose: &impl Fn(Uuid) -> EvidenceKey,
    snapshot: &impl Fn(bool) -> T,
) -> [u8; 32] {
    let owner = HistoryVisit {
        main,
        key: choose(employer),
    };
    let [draft, later] = owner.drafts();
    let before = snapshot(true);
    let unaffected = snapshot(false);
    let read = owner.input("read", json!({"draft":draft}));
    let mut wrong_envelope = native_request(APPLICATION_HISTORY, read.clone());
    wrong_envelope.body = InvokeBody::Json(json!({"input":read}));
    assert_eq!(
        get_ipc_response(main, wrong_envelope).err(),
        Some(json!("unavailable"))
    );
    let original = owner.read(&draft);
    assert!(events(&original).is_empty());
    assert!(before == snapshot(true));

    let applied =
        json!({"requestId":original["requestId"], "report":1, "kind":"applied", "date":null});
    let mut missing_date = applied.clone();
    missing_date.as_object_mut().unwrap().remove("date");
    assert!(owner.call("save", missing_date).is_null());
    let mut wrong_number = applied.clone();
    wrong_number["report"] = json!(2);
    assert!(owner.call("save", wrong_number).is_null());
    let mut unknown_request = applied.clone();
    unknown_request["requestId"] = json!(Uuid::new_v4());
    assert_eq!(
        owner.call("save", unknown_request),
        json!({"status":"unconfirmed"})
    );
    assert!(before == snapshot(true));

    // The later Check is the authority for confirming the omitted Save reply.
    let _ = owner.call("save", applied.clone());
    let after_apply = snapshot(true);
    assert!(before != after_apply);
    let mut altered = applied.clone();
    altered["date"] = json!("2000-02-29");
    assert_eq!(
        owner.call("check", altered),
        json!({"status":"unconfirmed"})
    );
    let mut crossed_draft = draft.clone();
    crossed_draft["document"] = later["document"].clone();
    assert!(owner.read(&crossed_draft).is_null());
    let recovered = owner.call("check", applied.clone());
    let application = event(&recovered, &applied, 1, "applied", Value::Null);
    assert_eq!(owner.call("check", applied.clone()), recovered);
    assert_eq!(owner.call("save", applied), json!({"status":"unconfirmed"}));
    assert!(after_apply == snapshot(true));

    // Switching the namesake retires the old detail and its writable offer.
    let other = HistoryVisit {
        main,
        key: choose(namesake),
    };
    assert!(other.read(&draft).is_null());
    assert!(owner.read(&draft).is_null());
    let reopened = HistoryVisit {
        main,
        key: choose(employer),
    };
    assert_eq!(reopened.drafts(), [draft.clone(), later.clone()]);
    assert!(events(&reopened.read(&later)).is_empty());
    let history = reopened.read(&draft);
    assert_eq!(events(&history), std::slice::from_ref(&application));
    let offer =
        json!({"requestId":history["requestId"],"report":1,"kind":"offer","date":"2000-02-29"});
    let recorded = reopened.call("save", offer.clone());
    let response = event(&recorded, &offer, 2, "offer", json!("2000-02-29"));
    assert_eq!(reopened.call("check", offer), recorded);
    let clean = snapshot(true);
    assert!(events(&reopened.read(&later)).is_empty());
    assert_eq!(
        events(&reopened.read(&draft)),
        [application.clone(), response.clone()]
    );
    assert!(snapshot(true) == clean && snapshot(false) == unaffected);
    digest(&[application, response])
}

pub(super) fn read_cold(main: &WebviewWindow<MockRuntime>, key: EvidenceKey, expected: [u8; 32]) {
    let reopened = HistoryVisit { main, key };
    let [first, later] = reopened.drafts();
    assert!(events(&reopened.read(&later)).is_empty());
    let history = reopened.read(&first);
    let rows = events(&history);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["kind"], "applied");
    assert_eq!(rows[1]["kind"], "offer");
    assert_eq!(
        digest(rows),
        expected,
        "the archived report changed during exclusion or restart"
    );
}

pub(super) fn refuse_agent(
    entries: &Entries,
    main: &WebviewWindow<MockRuntime>,
    caller: &Caller,
    issuer: &dyn ApplicantAuthority,
    goal: Uuid,
) {
    let parent = enter(entries, caller, issuer, goal);
    let (agent, _) = entries
        .open_person_agent(caller, parent, Some(issuer), |profile, selected| {
            crate::goal_agent::original_person_session(profile, &selected.to_string())
                .map_err(|_| Unavailable)
        })
        .expect("an ordinary Agent entry tied to the same original goal");
    let wrong = native_response(
        main,
        APPLICATION_HISTORY,
        json!({
            "operation":"read", "entry":agent, "evidence":Uuid::new_v4(),
            "draft":{"revision":1,"savedAt":1,"document":{},"source":{},"introduction":"Synthetic"},
        }),
    );
    assert_eq!(wrong.err(), Some(json!("stale_parent")));
}
