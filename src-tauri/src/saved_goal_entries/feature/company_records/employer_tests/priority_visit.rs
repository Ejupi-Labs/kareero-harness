//! Exercise the real child and IPC with the two existing synthetic employers.
use super::*;

struct Reader<'a> {
    main: &'a WebviewWindow<MockRuntime>,
    key: EvidenceKey,
}

impl Reader<'_> {
    fn invoke(&self, operation: &str, extra: Value) -> Value {
        let mut input =
            json!({"operation":operation,"entry":self.key.entry,"evidence":self.key.evidence});
        input
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let reply = native_reply(self.main, PRIORITIES, input);
        for private in [
            PERSONAL_EXPERIENCE,
            DISTINCT_EXPERIENCE,
            "Synthetic CV.pdf",
            "A second local introduction.",
        ] {
            assert!(!reply.to_string().contains(private));
        }
        reply
    }

    fn read(&self) -> Value {
        self.invoke("read", json!({}))
    }
    fn review(&self, change: Value) -> Value {
        self.invoke("review", json!({"change":change}))
    }
    fn finish(&self, operation: &str, review: &Value) -> Value {
        self.invoke(operation, json!({"requestId":review["requestId"]}))
    }
    fn save_and_check(&self, review: &Value) -> Value {
        assert!(review["requestId"].is_string());
        // Treat the first response as lost. Reopening the exact request
        // must read the one effect even after the pager was released.
        let saved = self.finish("save", review);
        let checked = self.finish("check", review);
        assert!(saved["kind"] == "saved" && checked == saved);
        let duplicate = self.finish("save", review);
        assert!(duplicate.is_null() || duplicate["kind"] != "saved");
        checked["view"].clone()
    }
    fn history(&self) -> Value {
        self.invoke("history", json!({"after":null}))
    }
}

fn criteria(weight: u8) -> Value {
    json!({"kind":"criteria","criteria":[
        {"text":"Remote work","team":null,"importance":weight},
        {"text":"Predictable shifts","team":"Platform","importance":2}
    ]})
}

pub(super) fn record<T: Eq>(
    main: &WebviewWindow<MockRuntime>,
    entries: &Entries,
    caller: &Caller,
    employer: Uuid,
    namesake: Uuid,
    choose: &impl Fn(Uuid) -> EvidenceKey,
    snapshot: &impl Fn(bool) -> T,
) {
    let reader = Reader {
        main,
        key: choose(employer),
    };
    let baseline = snapshot(true);
    let initial = reader.read();
    assert!(initial["assessment"]["criteriaRevision"] == 0);
    assert!(initial["assessment"]["attention"].is_null());
    assert_eq!(initial["comparison"].as_array().unwrap().len(), 2);
    assert!(
        reader
            .invoke("read", json!({"goal": Uuid::new_v4()}))
            .is_null()
    );
    let absent = reader.review(criteria(2));
    assert!(absent["firstSave"] == true);
    entries.with_priority_save_interrupted(caller, reader.key, || {
        assert!(reader.read() == initial);
        let abandoned = reader.review(criteria(1));
        assert!(abandoned["firstSave"] == true);
        let reviewed = reader.review(criteria(3));
        assert!(reviewed["firstSave"] == true);
        assert_ne!(abandoned["requestId"], reviewed["requestId"]);
        let old = reader.finish("save", &abandoned);
        assert!(old.is_null() || old["kind"] != "saved");
        assert!(snapshot(true) == baseline);
        let saved = reader.save_and_check(&reviewed);
        assert!(saved["assessment"]["criteriaRevision"] == 1);
    });
    let after_competitor = snapshot(true);
    assert!(reader.finish("check", &absent) == json!({"kind":"absent"}));
    assert!(
        reader.review(criteria(2)).is_null(),
        "Check silently replaced the priorities being edited"
    );
    assert!(snapshot(true) == after_competitor);
    let view = reader.read();
    let first = &view["assessment"];
    assert!(first["criteriaRevision"] == 1 && first["components"]["unknown"] == 5);
    assert!(first["attention"].is_null());
    let remote = &first["criteria"][0]["criterion"]["id"];
    let team = &first["criteria"][1]["criterion"]["id"];
    assert!(remote.is_string() && team.is_string());
    let invalid = reader.review(
        json!({"kind":"add","criterion":team,"direction":"supports","source":{"kind":"official"}}),
    );
    assert!(invalid.is_null());
    let addition=reader.review(json!({"kind":"add","criterion":remote,"direction":"supports","source":{"kind":"official"}}));
    assert!(addition["firstSave"] == false && addition["assessment"]["attention"] == 3);
    let rated = reader.save_and_check(&addition);
    assert!(rated["assessment"]["components"]["unknown"] == 2);
    let exact = &rated["assessment"]["criteria"][0]["judgments"][0];
    assert!(
        exact["official"] == true
            && exact["passage"]["quote"] == initial["official"]["passage"]["quote"]
    );
    let other = Reader {
        main,
        key: choose(namesake),
    };
    let namesake_view = other.read();
    assert!(namesake_view["assessment"]["criteriaRevision"] == 1);
    assert!(namesake_view["assessment"]["attention"].is_null());
    assert!(namesake_view["assessment"]["components"]["unknown"] == 5);
    assert!(reader.finish("check", &addition).is_null());
    assert!(other.finish("check", &addition)["kind"] != "saved");
    let here = Reader {
        main,
        key: choose(employer),
    };
    let current = here.read();
    assert!(current["assessment"] == rated["assessment"]);
    let history = here.history();
    assert!(history["after"].is_null() && history["entries"].as_array().unwrap().len() == 2);

    // Back to company rereads the same association before presenting Prepare.
    // The earlier drafts and both selected file versions must still be there.
    let before_prepare = snapshot(true);
    let offer = native_reply(
        main,
        DRAFT_COMMAND,
        json!({
            "entry":here.key.entry, "evidence":here.key.evidence, "operation":"prepare",
        }),
    );
    assert!(offer["status"] == "ready" && offer["head"] == 2);
    assert_eq!(offer["documents"].as_array().unwrap().len(), 2);
    assert!(snapshot(true) == before_prepare);
}

pub(super) fn read_cold(main: &WebviewWindow<MockRuntime>, key: EvidenceKey) {
    let reader = Reader { main, key };
    let now = reader.read();
    assert!(now["assessment"]["criteriaRevision"] == 1);
    assert!(now["assessment"]["attention"].is_null());
    assert!(now["assessment"]["components"]["unknown"] == 5);
    let earlier = reader.history();
    let changes = earlier["entries"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert!(changes[0]["assessment"]["attention"].is_null());
    assert!(changes[1]["assessment"]["attention"] == 3);
    assert!(changes[1]["assessment"]["criteria"][0]["judgments"][0]["official"] == true);
}
