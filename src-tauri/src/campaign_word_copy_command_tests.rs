use super::{Choice, CommandOwner, input, local_document, selection};
use gtk::ResponseType;
use serde_json::json;
use std::path::PathBuf;
use tauri::{Url, ipc::InvokeBody};

#[test]
fn a_native_choice_requires_an_explicit_local_folder_or_genuine_cancellation() {
    let folder = PathBuf::from("/synthetic/folder");
    assert_eq!(
        selection(ResponseType::Accept, Some(folder.clone())),
        Choice::Folder(folder.clone())
    );
    assert_eq!(selection(ResponseType::Accept, None), Choice::Failed);
    assert_eq!(
        selection(ResponseType::Accept, Some(PathBuf::from("relative"))),
        Choice::Failed
    );
    for response in [ResponseType::Cancel, ResponseType::DeleteEvent] {
        assert_eq!(selection(response, Some(folder.clone())), Choice::Cancelled);
    }
    for response in [
        ResponseType::None,
        ResponseType::Reject,
        ResponseType::Close,
    ] {
        assert_eq!(selection(response, Some(folder.clone())), Choice::Failed);
    }
}

#[test]
fn the_bridge_hands_only_a_bounded_closed_envelope_to_the_owner() {
    let closed = InvokeBody::Json(json!({"input": {"reference": null}}));
    assert!(input("main", &closed).is_some());
    assert!(input("other", &closed).is_none());
    for invalid in [
        InvokeBody::Raw(vec![1, 2, 3]),
        InvokeBody::Json(json!({"input": null})),
        InvokeBody::Json(json!({"input": {}, "path": "/synthetic/folder"})),
        InvokeBody::Json(json!({"input": {"reference": "x".repeat(512 * 1024)}})),
    ] {
        assert!(input("main", &invalid).is_none());
    }
}

#[test]
fn the_bridge_exposes_only_the_original_local_main_document() {
    for local in [
        "tauri://localhost/index.html",
        "http://tauri.localhost/",
        "https://tauri.localhost/index.html",
    ] {
        assert!(local_document(&Url::parse(local).unwrap(), false));
    }
    for foreign in [
        "https://example.test/",
        "tauri://localhost/other.html",
        "https://tauri.localhost:8000/",
        "https://tauri.localhost.example.test/",
        "tauri://user@localhost/",
        "http://127.0.0.1:1420/",
    ] {
        assert!(!local_document(&Url::parse(foreign).unwrap(), false));
    }
    assert!(local_document(
        &Url::parse("http://127.0.0.1:1420/").unwrap(),
        true
    ));
}

#[test]
fn replacement_retires_an_operation_captured_before_worker_or_chooser_start() {
    let main = CommandOwner::default();
    let original = main.visit();
    assert!(original.current());
    main.retire();
    assert!(!original.current());
    assert!(main.visit().current());
}
