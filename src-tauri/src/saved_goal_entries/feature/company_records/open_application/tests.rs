//! Use the same raw envelope as the actual main-window command.
use super::*;
use serde_json::{Value, json};
use tauri::ipc::InvokeBody;

#[test]
fn checking_a_company_source_can_still_suspend_with_its_private_editor() {
    fn require_sync<T: Sync>() {}
    require_sync::<super::super::official_page::PendingPageCheck>();
}

fn invocation() -> Value {
    json!({"request":{
        "operation":"save", "entry":Uuid::new_v4(), "evidence":Uuid::new_v4(),
        "requestId":Uuid::new_v4(), "fileVersionId":Uuid::new_v4(), "introduction":"  I can help\nwith the next shift.  "
    }})
}

fn accepts(body: Value) -> bool {
    decode("main", &InvokeBody::Json(body)).is_ok()
}

#[test]
fn the_draft_has_no_renderer_destination_authority_or_byte_access() {
    let source = invocation();
    assert!(accepts(source.clone()));
    assert!(decode("secondary", &InvokeBody::Json(source.clone())).is_err());
    assert!(decode("main", &InvokeBody::Raw(vec![])).is_err());
    for name in [
        "employer",
        "company",
        "applicant",
        "path",
        "bytes",
        "destination",
        "send",
        "scope",
        "head",
        "extra",
    ] {
        let mut crossed = source.clone();
        crossed["request"][name] = json!(true);
        assert!(!accepts(crossed));
    }
    let mut crossed = source.clone();
    crossed["extra"] = json!(true);
    assert!(!accepts(crossed));
    for name in ["entry", "evidence", "fileVersionId", "requestId"] {
        for invalid in [
            Uuid::nil().to_string(),
            Uuid::new_v4().simple().to_string(),
            "../CV.pdf".to_owned(),
        ] {
            let mut crossed = source.clone();
            crossed["request"][name] = json!(invalid);
            assert!(!accepts(crossed));
        }
    }
}

#[test]
fn a_local_review_cannot_become_a_save_or_a_delivery() {
    let mut sample = invocation();
    for operation in [
        "history", "prepare", "send", "apply", "offer", "submit", "publish",
    ] {
        sample["request"]["operation"] = json!(operation);
        assert!(!accepts(sample.clone()));
    }
    sample["request"]["operation"] = json!("check");
    assert!(accepts(sample.clone()));
    for text in [
        " ".to_owned(),
        "\u{200b}".to_owned(),
        "hello\0".to_owned(),
        "a\u{202e}b".to_owned(),
        "é".repeat(2049),
    ] {
        sample["request"]["introduction"] = json!(text);
        assert!(!accepts(sample.clone()));
    }
    let selected = json!({"entry":Uuid::new_v4(),"evidence":Uuid::new_v4(),"operation":"history","before":null});
    assert!(accepts(json!({"request":selected})));
    for before in [
        json!(-1),
        json!(0),
        json!(1.5),
        json!("5"),
        json!(4_294_967_296u64),
    ] {
        let mut crossed = selected.clone();
        crossed["before"] = before;
        assert!(!accepts(json!({"request":crossed})));
    }
}

#[test]
fn a_passive_check_matches_the_entire_first_intent() {
    let form = invocation();
    let decoded = decode("main", &InvokeBody::Json(form.clone())).unwrap();
    let Action::Save(intent) = decoded else {
        panic!("Expected a local Save");
    };
    let frozen = Request {
        request: intent.request_id,
        expected_head: 2,
        document: Document {
            file_version_id: intent.file_version_id,
            filename: "CV.pdf".to_owned(),
            format: "pdf".to_owned(),
            content_digest: "d".repeat(64),
        },
        introduction: intent.introduction.clone(),
    };
    assert!(intent.matches(&frozen));
    assert_eq!(frozen.introduction, "  I can help\nwith the next shift.  ");
    for name in ["requestId", "fileVersionId", "introduction"] {
        let mut other = form.clone();
        other["request"]["operation"] = json!("check");
        other["request"][name] = json!(Uuid::new_v4());
        let Action::Check(changed) = decode("main", &InvokeBody::Json(other)).unwrap() else {
            panic!("Expected Check");
        };
        assert!(!changed.matches(&frozen));
    }
}
