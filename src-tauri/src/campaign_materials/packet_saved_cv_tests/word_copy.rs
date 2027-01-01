//! Real generated documents, folder choice, visit retirement and a cold check.
use super::*;
use crate::campaign_document_packet::saved_cv::word_copy::Owner;
use std::{os::unix::fs::PermissionsExt, path::PathBuf};

const COLD_COPY: &str = "word-copy-return.json";

fn review(root: &Path, reference: &Value) -> Value {
    Owner::review("main", root, &json!({"input":{"reference":reference}}))
}

fn request_copy(reference: &Value, letter: bool, action: &str) -> Value {
    json!({"input":{"reference":reference,"letterIndex":letter.then_some(1),"action":action}})
}

fn chosen(owner: &Owner, root: &Path, request: &Value, parent: &Path) -> Value {
    let pending = owner.begin("main", root, request).unwrap();
    assert!(pending.current());
    let title = pending.title();
    let data = &request["input"];
    assert!(
        title.contains(
            data["reference"]["packet"]["operation"]["packetVersionId"]
                .as_str()
                .unwrap()
        )
    );
    assert_eq!(
        title.contains("Cover letter.docx"),
        !data["letterIndex"].is_null()
    );
    assert!(title.contains("CV variant.docx"));
    assert!(
        pending
            .accept_label()
            .contains(if data["action"] == "check" {
                "Check"
            } else {
                "Save"
            })
    );
    let choice = pending.choose(Some(parent));
    let ticket = Uuid::parse_str(choice["ticket"].as_str().unwrap()).unwrap();
    assert_eq!(ticket.get_version_num(), 4);
    let mut submitted = request.clone();
    submitted["input"]["ticket"] = json!(ticket);
    let mut expected = submitted["input"].clone();
    expected["state"] = json!("chosen");
    assert_eq!(choice, expected);
    submitted
}

fn result(root: &Path, request: &Value, parent: &Path, state: &str) {
    let owner = Owner::default();
    let ticket = chosen(&owner, root, request, parent);
    let mut expected = request["input"].clone();
    expected["state"] = json!(state);
    assert_eq!(owner.finish("main", root, &ticket), expected);
    assert_eq!(
        owner.finish("main", root, &ticket),
        json!({"state":"unavailable"})
    );
}

fn output(parent: &Path, reference: &Value) -> PathBuf {
    parent.join(format!(
        "Kareero application {}",
        reference["packet"]["operation"]["packetVersionId"]
            .as_str()
            .unwrap()
    ))
}

fn choice_boundaries(root: &Path, reference: &Value, other: &Value, parent: &Path) {
    let owner = Owner::default();
    let request = request_copy(reference, true, "save");
    let unavailable = json!({"state":"unavailable"});
    let input = json!({"input":{"reference":reference}});
    assert_eq!(Owner::review("other", root, &input), unavailable);
    assert_eq!(
        Owner::review(
            "main",
            root,
            &json!({"input":{"reference":reference,"folder":"mine"}})
        ),
        unavailable
    );
    assert!(owner.begin("other", root, &request).is_err());
    let mut wrong = request.clone();
    wrong["input"]["letterIndex"] = json!(0);
    assert!(owner.begin("main", root, &wrong).is_err());
    assert!(
        owner
            .begin(
                "main",
                root,
                &json!({"input":{"reference":reference,"action":"save"}})
            )
            .is_err()
    );
    let pending = owner.begin("main", root, &request).unwrap();
    assert!(owner.begin("main", root, &request).is_err());
    assert_eq!(pending.choose(None), json!({"state":"cancelled"}));
    // A folder which everybody can change holds no choice, and the next one can.
    let folder = |mode| fs::set_permissions(parent, fs::Permissions::from_mode(mode)).unwrap();
    folder(0o777);
    let pending = owner.begin("main", root, &request).unwrap();
    assert_eq!(pending.choose(Some(parent)), json!({"state":"shared"}));
    assert_eq!(fs::read_dir(parent).unwrap().count(), 0);
    folder(0o700);
    let old = owner.begin("main", root, &request).unwrap();
    owner.retire();
    assert!(!old.current());
    let current = owner.begin("main", root, &request).unwrap();
    assert_eq!(old.choose(Some(parent)), unavailable);
    assert!(current.current());
    drop(current);
    let first = chosen(&owner, root, &request, parent);
    let second = chosen(&owner, root, &request, parent);
    assert_ne!(first, second);
    assert_eq!(owner.finish("main", root, &first), unavailable);
    owner.retire();
    assert_eq!(owner.finish("main", root, &second), unavailable);
    for (field, wrong) in [
        ("action", json!("check")),
        ("letterIndex", Value::Null),
        ("reference", other.clone()),
        ("folder", json!("elsewhere")),
        ("ticket", json!(Uuid::new_v4())),
    ] {
        let mut submitted = chosen(&owner, root, &request, parent);
        submitted["input"][field] = wrong;
        assert_eq!(owner.finish("main", root, &submitted), unavailable);
    }
    let expired = chosen(&owner, root, &request, parent);
    owner.expire_for_test();
    assert_eq!(owner.finish("main", root, &expired), unavailable);
    let ticket = chosen(&owner, root, &request, parent);
    assert_eq!(owner.finish("other", root, &ticket), unavailable);
    assert_eq!(owner.finish("main", parent, &ticket), unavailable);
    assert_eq!(fs::read_dir(parent).unwrap().count(), 0);
}

pub(super) fn save(
    root: &Path,
    reference: &Value,
    ordinary: &Value,
    word: &StoredDocument,
    letter: &StoredDocument,
) -> tempfile::TempDir {
    let outside = tempfile::tempdir().unwrap();
    let parent = outside.path();
    fs::set_permissions(parent, fs::Permissions::from_mode(0o700)).unwrap();
    let alone = parent.join("cv-only");
    let before = files(root);
    for selected in [reference, ordinary] {
        assert_eq!(
            review(root, selected),
            json!({"state":"ready","reference":selected,"letterIndex":1})
        );
    }
    choice_boundaries(root, reference, ordinary, parent);
    let save_pair = request_copy(reference, true, "save");
    result(
        root,
        &request_copy(reference, true, "check"),
        parent,
        "missing",
    );
    assert_eq!(fs::read_dir(parent).unwrap().count(), 0);
    fs::create_dir(&alone).unwrap();
    fs::set_permissions(&alone, fs::Permissions::from_mode(0o700)).unwrap();
    result(
        root,
        &request_copy(reference, false, "save"),
        &alone,
        "saved",
    );
    result(root, &save_pair, parent, "saved");
    result(root, &save_pair, parent, "exists");
    let only = output(&alone, reference);
    let both = output(parent, reference);
    let cv = original_bytes(root, word);
    assert_eq!(files(&only).len(), 1);
    assert_eq!(fs::read(only.join(DOCUMENT_NAME)).unwrap(), cv);
    assert_eq!(files(&both).len(), 2);
    assert_eq!(fs::read(both.join(DOCUMENT_NAME)).unwrap(), cv);
    assert_eq!(
        fs::read(both.join("Cover letter.docx")).unwrap(),
        original_bytes(root, letter)
    );
    result(
        root,
        &request_copy(ordinary, false, "save"),
        parent,
        "saved",
    );
    assert_ne!(
        fs::read(output(parent, ordinary).join(DOCUMENT_NAME)).unwrap(),
        cv
    );
    assert_eq!(files(root), before);
    save_fixture(root, COLD_COPY, &json!({"parent":parent}));
    outside
}

pub(super) fn changed_letter(root: &Path, reference: &Value, letter: &StoredDocument) {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let owner = Owner::default();
    let request = request_copy(reference, true, "save");
    let ticket = chosen(&owner, root, &request, dir.path());
    modify(
        root,
        career_documents::FILE,
        "UPDATE document_versions SET bytes=zeroblob(length(bytes)) WHERE version_id=?",
        &letter.file_version_id,
        || {
            assert!(review(root, reference)["letterIndex"].is_null());
            assert!(Owner::default().begin("main", root, &request).is_err());
            assert_eq!(
                owner.finish("main", root, &ticket),
                json!({"state":"unavailable"})
            );
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        },
    );
}

pub(super) fn cold(root: &Path, reference: &Value, restored: &Value) {
    let held: Value = load_fixture(root, COLD_COPY);
    let parent = Path::new(held["parent"].as_str().unwrap());
    let pair = output(parent, reference);
    let before = files(&pair);
    result(
        root,
        &request_copy(reference, true, "check"),
        parent,
        "matches",
    );
    result(
        root,
        &request_copy(reference, false, "check"),
        parent,
        "different",
    );
    result(
        root,
        &request_copy(reference, false, "check"),
        &parent.join("cv-only"),
        "matches",
    );
    result(
        root,
        &request_copy(restored, true, "check"),
        parent,
        "missing",
    );
    assert_eq!(before, files(&pair));
    assert!(!output(parent, restored).exists());
}
