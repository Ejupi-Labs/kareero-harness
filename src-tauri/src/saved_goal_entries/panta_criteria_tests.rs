use super::{panta_criteria::*, *};
use crate::goals::CreateGoalInput;
use serde_json::{Value, json};
use std::{fs, os::unix::fs::symlink};

mod reopen_search;

struct Fixture {
    _temporary: tempfile::TempDir,
    caller: Caller,
    first: Uuid,
    second: Uuid,
}

impl Fixture {
    fn new() -> Self {
        let temporary = tempfile::tempdir().unwrap();
        let caller = Caller {
            window: "main".into(),
            profile: temporary.path().join("profile"),
        };
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        for id in [first, second] {
            GoalStore::new(&caller.profile)
                .create_goal(CreateGoalInput {
                    id: id.to_string(),
                    title: "Synthetic goal".into(),
                    aim: Some("Private test aim".into()),
                })
                .unwrap();
        }
        Self {
            _temporary: temporary,
            caller,
            first,
            second,
        }
    }

    fn open(&self, entries: &Entries, id: Uuid) -> Uuid {
        let opening = entries.begin_open().unwrap();
        entries.accept_goal(&self.caller, opening, id).unwrap();
        opening
    }

    fn read(&self, entries: &Entries, entry: Uuid, goal: Uuid) -> Result<Receipt, CriteriaError> {
        entries.read_criteria(
            &self.caller,
            json!({"entry": entry.to_string(), "goalId": goal.to_string()}),
        )
    }

    fn change(&self, entries: &Entries, input: Value) -> Result<Receipt, CriteriaError> {
        entries.change_criteria(&self.caller, input)
    }

    fn record_path(&self, goal: Uuid) -> std::path::PathBuf {
        self.caller
            .profile
            .join(format!("panta-search-criteria-{goal}.json"))
    }
}

fn criteria() -> Value {
    json!({"terms":"quality engineer", "canton":"BS", "location":"physical_ch", "internshipOnly":false})
}

fn change(entry: Uuid, goal: Uuid, revision: &str, request: Uuid, values: Value) -> Value {
    json!({"entry": entry.to_string(), "goalId":goal.to_string(), "expectedRevision":revision,
        "requestId":request.to_string(), "criteria":values})
}

#[test]
fn saved_criteria_reopen_across_person_routes_and_do_not_create_provider_budget() {
    let f = Fixture::new();
    let entries = Entries::default();
    let direct = f.open(&entries, f.first);
    let empty = f.read(&entries, direct, f.first).unwrap();
    assert_eq!(
        json!(empty.snapshot),
        json!({"goalId":f.first.to_string(),"revision":"initial","requestId":null,"criteria":null})
    );
    assert!(!f.record_path(f.first).exists());
    let request = Uuid::new_v4();
    let input = change(direct, f.first, "initial", request, criteria());
    let receipt = f.change(&entries, input.clone()).unwrap();
    let saved = json!(receipt.snapshot);
    assert_eq!(saved["criteria"], criteria());
    assert_eq!(saved["requestId"], request.to_string());
    assert_ne!(saved["revision"], "initial");
    assert_eq!(json!(f.change(&entries, input).unwrap().snapshot), saved);
    assert!(entries.release_criteria(&f.caller, &receipt).is_ok());
    drop(entries);

    let entries = Entries::default();
    let direct = f.open(&entries, f.first);
    let parent = Uuid::parse_str(
        &entries
            .transition(&f.caller, direct, Move::OpenAgent, |_, _| Ok(()))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        f.read(&entries, parent, f.first).err(),
        Some(CriteriaError::Unavailable)
    );
    let child = Uuid::parse_str(
        &entries
            .transition(&f.caller, parent, Move::OpenSearch, |_, _| Ok(()))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        json!(f.read(&entries, child, f.first).unwrap().snapshot),
        saved
    );
    let updated = json!({"terms":"process technician", "canton":null, "location":"remote_ch_eligible", "internshipOnly":true});
    let next = f
        .change(
            &entries,
            change(
                child,
                f.first,
                saved["revision"].as_str().unwrap(),
                Uuid::new_v4(),
                updated.clone(),
            ),
        )
        .unwrap();
    assert_eq!(json!(next.snapshot)["criteria"], updated);
    let other = f.open(&entries, f.second);
    assert_eq!(
        json!(f.read(&entries, other, f.second).unwrap().snapshot)["criteria"],
        Value::Null
    );
    assert_eq!(
        f.read(&entries, other, f.first).err(),
        Some(CriteriaError::Unavailable)
    );
    assert_eq!(
        f.read(&entries, child, f.first).err(),
        Some(CriteriaError::Unavailable)
    );
    assert!(!f.caller.profile.join("swiss-listing-access").exists());
}

#[test]
fn removal_keeps_receipt_and_rejects_delayed_create_and_reused_request() {
    let f = Fixture::new();
    let entries = Entries::default();
    let entry = f.open(&entries, f.first);
    let request = Uuid::new_v4();
    let create = change(entry, f.first, "initial", request, criteria());
    let original = json!(f.change(&entries, create.clone()).unwrap().snapshot);
    let removal = change(
        entry,
        f.first,
        original["revision"].as_str().unwrap(),
        Uuid::new_v4(),
        Value::Null,
    );
    let removed = json!(f.change(&entries, removal.clone()).unwrap().snapshot);
    assert_eq!(removed["criteria"], Value::Null);
    assert_eq!(
        json!(f.change(&entries, removal.clone()).unwrap().snapshot),
        removed
    );
    assert_eq!(f.change(&entries, create).err(), Some(CriteriaError::Stale));
    let mut reused = removal;
    reused["criteria"] = criteria();
    assert!(f.change(&entries, reused).is_err());
    assert!(
        f.change(
            &entries,
            change(
                entry,
                f.first,
                removed["revision"].as_str().unwrap(),
                Uuid::new_v4(),
                Value::Null
            )
        )
        .is_err()
    );
    let durable = fs::read_to_string(f.record_path(f.first)).unwrap();
    assert!(!durable.contains("quality engineer"));
    assert!(!durable.contains("Private test aim"));
    assert!(!durable.contains("Synthetic goal"));
    drop(entries);
    let reopened = Entries::default();
    let entry = f.open(&reopened, f.first);
    assert_eq!(
        json!(f.read(&reopened, entry, f.first).unwrap().snapshot),
        removed
    );
}

#[test]
fn wire_requires_all_fields_and_uses_exact_reviewed_brief() {
    let f = Fixture::new();
    let entries = Entries::default();
    let entry = f.open(&entries, f.first);
    let original = change(entry, f.first, "initial", Uuid::new_v4(), criteria());
    for key in [
        "entry",
        "goalId",
        "expectedRevision",
        "requestId",
        "criteria",
    ] {
        let mut bad = original.clone();
        bad.as_object_mut().unwrap().remove(key);
        assert_eq!(
            f.change(&entries, bad).err(),
            Some(CriteriaError::Validation)
        );
    }
    for key in ["terms", "canton", "location", "internshipOnly"] {
        let mut bad = original.clone();
        bad["criteria"].as_object_mut().unwrap().remove(key);
        assert_eq!(
            f.change(&entries, bad).err(),
            Some(CriteriaError::Validation)
        );
    }
    for (field, invalid) in [
        ("terms", json!(" leading")),
        ("terms", json!("overrun ".repeat(13))),
        ("terms", json!("é".repeat(101))),
        ("terms", json!("https://example.test")),
        ("canton", json!("bs")),
        ("location", json!("physical")),
        ("internshipOnly", json!(null)),
        ("extra", json!(false)),
    ] {
        let mut bad = original.clone();
        bad["criteria"][field] = invalid;
        assert_eq!(
            f.change(&entries, bad).err(),
            Some(CriteriaError::Validation)
        );
    }
    let mut bad = original.clone();
    bad["requestId"] = json!("00000000-0000-0000-0000-000000000000");
    assert_eq!(
        f.change(&entries, bad).err(),
        Some(CriteriaError::Validation)
    );
    let mut bad = original.clone();
    bad["extra"] = json!(true);
    assert_eq!(
        f.change(&entries, bad).err(),
        Some(CriteriaError::Validation)
    );
    assert!(!f.record_path(f.first).exists());
}

#[test]
fn competing_writers_admit_one_revision_and_held_reply_refuses_changed_storage_or_route() {
    let f = Fixture::new();
    let first = Entries::default();
    let second = Entries::default();
    let one = f.open(&first, f.first);
    let two = f.open(&second, f.first);
    std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            f.change(
                &first,
                change(one, f.first, "initial", Uuid::new_v4(), criteria()),
            )
        });
        let b = scope.spawn(|| {
            f.change(
                &second,
                change(two, f.first, "initial", Uuid::new_v4(), criteria()),
            )
        });
        let result = (a.join().unwrap(), b.join().unwrap());
        assert!(matches!(
            result,
            (Ok(_), Err(CriteriaError::Stale)) | (Err(CriteriaError::Stale), Ok(_))
        ));
    });
    let old = f.read(&first, one, f.first).unwrap();
    let revision = json!(old.snapshot)["revision"]
        .as_str()
        .unwrap()
        .to_string();
    let next = f.change(&second, change(two, f.first, &revision, Uuid::new_v4(), json!({"terms":"process technician", "canton":null, "location":null, "internshipOnly":true}))).unwrap();
    assert!(first.release_criteria(&f.caller, &old).is_err());
    f.open(&second, f.first);
    assert!(second.release_criteria(&f.caller, &next).is_err());
}

#[test]
fn malformed_linked_oversized_and_replaced_goal_storage_never_becomes_empty() {
    let f = Fixture::new();
    let entries = Entries::default();
    let entry = f.open(&entries, f.first);
    let write = change(entry, f.first, "initial", Uuid::new_v4(), criteria());
    let path = f.record_path(f.first);
    let check = || {
        assert_eq!(
            f.read(&entries, entry, f.first).err(),
            Some(CriteriaError::Unreadable)
        );
        assert_eq!(
            f.change(&entries, write.clone()).err(),
            Some(CriteriaError::Unreadable)
        );
    };
    let outside = f._temporary.path().join("other");
    fs::write(&outside, "fixture").unwrap();
    symlink(&outside, &path).unwrap();
    check();
    fs::remove_file(&path).unwrap();
    fs::hard_link(&outside, &path).unwrap();
    check();
    fs::remove_file(&path).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::write(&path, "malformed").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    check();
    fs::write(&path, vec![b'x'; 65_536]).unwrap();
    check();
    fs::remove_file(&path).unwrap();
    let receipt = f.change(&entries, write.clone()).unwrap();
    let db = rusqlite::Connection::open(f.caller.profile.join("goals.sqlite3")).unwrap();
    db.execute(
        "UPDATE goals SET created_at='2000-01-01T00:00:00.000Z' WHERE id=?1",
        [f.first.to_string()],
    )
    .unwrap();
    drop(db);
    assert!(entries.release_criteria(&f.caller, &receipt).is_err());
    assert_eq!(
        f.read(&entries, entry, f.first).err(),
        Some(CriteriaError::Unavailable)
    );
    let reopened = f.open(&entries, f.first);
    assert_eq!(
        f.read(&entries, reopened, f.first).err(),
        Some(CriteriaError::Unreadable)
    );
}

#[test]
fn abandoned_staging_is_never_used_as_a_setting_and_confirmed_removal_retires_it() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fixture::new();
    let entries = Entries::default();
    let entry = f.open(&entries, f.first);
    let create = change(entry, f.first, "initial", Uuid::new_v4(), criteria());
    let original = json!(f.change(&entries, create).unwrap().snapshot);
    let staging = f
        .caller
        .profile
        .join(format!(".panta-search-criteria-{}.pending", f.first));
    let provider = f.caller.profile.join("swiss-listing-access");
    fs::create_dir(&provider).unwrap();
    let ledger = provider.join("request-budget.sqlite3");
    fs::write(&ledger, b"independent provider fixture").unwrap();
    let remove = change(
        entry,
        f.first,
        original["revision"].as_str().unwrap(),
        Uuid::new_v4(),
        Value::Null,
    );
    let outside = f._temporary.path().join("outside");
    fs::write(&outside, "different data").unwrap();
    symlink(&outside, &staging).unwrap();
    assert_eq!(
        json!(f.read(&entries, entry, f.first).unwrap().snapshot),
        original
    );
    assert_eq!(
        f.change(&entries, remove.clone()).err(),
        Some(CriteriaError::Unavailable)
    );
    assert_eq!(fs::read_to_string(&outside).unwrap(), "different data");
    fs::remove_file(&staging).unwrap();
    fs::write(&staging, "interrupted candidate with private terms").unwrap();
    fs::set_permissions(&staging, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        json!(f.read(&entries, entry, f.first).unwrap().snapshot),
        original
    );
    assert!(staging.exists());
    let removed = f.change(&entries, remove).unwrap();
    assert_eq!(json!(removed.snapshot)["criteria"], Value::Null);
    assert!(!staging.exists());
    assert_eq!(
        fs::read(&ledger).unwrap().as_slice(),
        b"independent provider fixture"
    );
}

#[test]
fn saved_criteria_wire_requires_objects_and_preserves_the_prior_revision() {
    let f = Fixture::new();
    let entries = Entries::default();
    let entry = f.open(&entries, f.first);
    let request = Uuid::new_v4();
    let values_as_array = json!(["quality engineer", "BS", "physical_ch", false]);
    assert_eq!(
        entries
            .read_criteria(&f.caller, json!([entry.to_string(), f.first.to_string()]))
            .err(),
        Some(CriteriaError::Unavailable)
    );
    let base_as_array = json!([
        entry.to_string(),
        f.first.to_string(),
        "initial",
        request.to_string(),
        criteria()
    ]);
    assert_eq!(
        f.change(&entries, base_as_array).err(),
        Some(CriteriaError::Validation)
    );
    let values_as_array_input = change(entry, f.first, "initial", request, values_as_array.clone());
    assert_eq!(
        f.change(&entries, values_as_array_input).err(),
        Some(CriteriaError::Validation)
    );
    let mut location_as_map = criteria();
    location_as_map["location"] = json!({"physical_ch": null});
    assert_eq!(
        f.change(
            &entries,
            change(entry, f.first, "initial", request, location_as_map.clone())
        )
        .err(),
        Some(CriteriaError::Validation)
    );
    assert!(!f.record_path(f.first).exists());
    assert_eq!(
        json!(f.read(&entries, entry, f.first).unwrap().snapshot)["revision"],
        "initial"
    );

    let receipt = f
        .change(
            &entries,
            change(entry, f.first, "initial", request, criteria()),
        )
        .unwrap();
    let saved = json!(receipt.snapshot);
    let previous = fs::read(f.record_path(f.first)).unwrap();
    let revision = saved["revision"].as_str().unwrap();
    let next = Uuid::new_v4();
    assert_eq!(
        f.change(
            &entries,
            json!([
                entry.to_string(),
                f.first.to_string(),
                revision,
                next.to_string(),
                null
            ])
        )
        .err(),
        Some(CriteriaError::Validation)
    );
    assert_eq!(
        f.change(
            &entries,
            change(entry, f.first, revision, next, values_as_array)
        )
        .err(),
        Some(CriteriaError::Validation)
    );
    assert_eq!(
        f.change(
            &entries,
            change(entry, f.first, revision, next, location_as_map)
        )
        .err(),
        Some(CriteriaError::Validation)
    );
    assert_eq!(
        json!(f.read(&entries, entry, f.first).unwrap().snapshot),
        saved
    );
    assert_eq!(fs::read(f.record_path(f.first)).unwrap(), previous);
}

#[test]
fn stored_criteria_requires_objects_with_unique_fields_at_every_level() {
    let f = Fixture::new();
    let entries = Entries::default();
    let entry = f.open(&entries, f.first);
    let original = f
        .change(
            &entries,
            change(entry, f.first, "initial", Uuid::new_v4(), criteria()),
        )
        .unwrap();
    let snapshot = json!(original.snapshot);
    let path = f.record_path(f.first);
    let committed = fs::read_to_string(&path).unwrap();
    let record: Value = serde_json::from_str(&committed).unwrap();
    let fresh = change(
        entry,
        f.first,
        snapshot["revision"].as_str().unwrap(),
        Uuid::new_v4(),
        Value::Null,
    );
    let as_array = json!([
        record["version"],
        record["profile"],
        record["goalCreatedAt"],
        record["baseRevision"],
        record["snapshot"]
    ]);
    let mut profile_array = record.clone();
    profile_array["profile"] = json!([record["profile"]["device"], record["profile"]["inode"]]);
    let mut snapshot_array = record.clone();
    snapshot_array["snapshot"] = json!([
        snapshot["goalId"],
        snapshot["revision"],
        snapshot["requestId"],
        snapshot["criteria"]
    ]);
    let mut criteria_array = record.clone();
    criteria_array["snapshot"]["criteria"] =
        json!(["quality engineer", "BS", "physical_ch", false]);
    let mut location_map = record.clone();
    location_map["snapshot"]["criteria"]["location"] = json!({"physical_ch": null});
    for malformed in [
        as_array,
        profile_array,
        snapshot_array,
        criteria_array,
        location_map,
    ] {
        let bytes = serde_json::to_vec(&malformed).unwrap();
        fs::write(&path, &bytes).unwrap();
        assert_eq!(
            f.read(&entries, entry, f.first).err(),
            Some(CriteriaError::Unreadable)
        );
        assert_eq!(
            f.change(&entries, fresh.clone()).err(),
            Some(CriteriaError::Unreadable)
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    for (field, value) in [
        ("version", &record["version"]),
        ("device", &record["profile"]["device"]),
        ("revision", &snapshot["revision"]),
        ("terms", &snapshot["criteria"]["terms"]),
    ] {
        let field = format!("\"{field}\":{value}");
        assert!(committed.contains(&field));
        let malformed = committed.replacen(&field, &format!("{field},{field}"), 1);
        fs::write(&path, &malformed).unwrap();
        assert_eq!(
            f.read(&entries, entry, f.first).err(),
            Some(CriteriaError::Unreadable)
        );
        assert_eq!(
            f.change(&entries, fresh.clone()).err(),
            Some(CriteriaError::Unreadable)
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), malformed);
    }
    fs::write(&path, &committed).unwrap();
    assert_eq!(
        json!(f.read(&entries, entry, f.first).unwrap().snapshot),
        snapshot
    );
}

#[test]
fn saved_criteria_invoke_requires_the_single_input_envelope() {
    use tauri::ipc::InvokeBody;
    let input = json!({"entry": Uuid::new_v4().to_string(), "goalId": Uuid::new_v4().to_string()});
    let ordinary = InvokeBody::Json(json!({"input": input}));
    assert_eq!(criteria_input(&ordinary), Some(&input));
    for invalid in [
        InvokeBody::Raw(vec![1]),
        InvokeBody::Json(Value::Null),
        InvokeBody::Json(json!({})),
        InvokeBody::Json(input.clone()),
        InvokeBody::Json(json!({"input": input, "goalId": "other"})),
        InvokeBody::Json(json!({"input": null})),
        InvokeBody::Json(json!({"input": [input]})),
    ] {
        assert!(criteria_input(&invalid).is_none());
    }
}

/// Change only the profile numbers of one record, as though it had been written
/// while the disk had other ones.
fn record_other_numbers(path: &std::path::Path, change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut record: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    change(&mut record["profile"]);
    let bytes = serde_json::to_vec(&record).unwrap();
    fs::write(path, &bytes).unwrap();
    bytes
}

fn renumber(profile: &mut Value) {
    profile["device"] = json!(profile["device"].as_u64().unwrap() + (1 << 20));
}

#[test]
fn a_renumbered_disk_keeps_saved_criteria_readable_replaceable_and_removable() {
    let f = Fixture::new();
    let entries = Entries::default();
    let entry = f.open(&entries, f.first);
    let create = change(entry, f.first, "initial", Uuid::new_v4(), criteria());
    let saved = json!(f.change(&entries, create.clone()).unwrap().snapshot);
    let recorded = record_other_numbers(&f.record_path(f.first), renumber);

    let read = f.read(&entries, entry, f.first).unwrap();
    assert_eq!(json!(read.snapshot), saved);
    assert!(entries.release_criteria(&f.caller, &read).is_ok());
    assert_eq!(json!(f.change(&entries, create).unwrap().snapshot), saved);
    assert_eq!(fs::read(f.record_path(f.first)).unwrap(), recorded);

    let updated = json!({"terms":"process technician", "canton":null, "location":null, "internshipOnly":true});
    let revision = saved["revision"].as_str().unwrap();
    let replacement = change(entry, f.first, revision, Uuid::new_v4(), updated.clone());
    let next = json!(f.change(&entries, replacement).unwrap().snapshot);
    assert_eq!(next["criteria"], updated);

    record_other_numbers(&f.record_path(f.first), renumber);
    let revision = next["revision"].as_str().unwrap();
    let removal = change(entry, f.first, revision, Uuid::new_v4(), Value::Null);
    assert_eq!(
        json!(f.change(&entries, removal).unwrap().snapshot)["criteria"],
        Value::Null
    );
}

/// Put a copy of the whole profile where the original was, as a restored backup
/// does, and keep the original beside it. Returns where the original went.
fn copy_the_profile(f: &Fixture) -> std::path::PathBuf {
    let held = f.caller.profile.with_extension("held");
    fs::rename(&f.caller.profile, &held).unwrap();
    fs::create_dir(&f.caller.profile).unwrap();
    fs::set_permissions(
        &f.caller.profile,
        fs::metadata(&held).unwrap().permissions(),
    )
    .unwrap();
    for leaf in fs::read_dir(&held).unwrap() {
        let leaf = leaf.unwrap();
        fs::copy(leaf.path(), f.caller.profile.join(leaf.file_name())).unwrap();
    }
    held
}

/// What the window receives.
fn released(f: &Fixture, entries: &Entries, receipt: &Receipt) -> Value {
    use tauri::ipc::{InvokeResponseBody, IpcResponse};
    let response = entries.release_criteria(&f.caller, receipt).unwrap();
    match response.body().unwrap() {
        InvokeResponseBody::Json(text) => serde_json::from_str(&text).unwrap(),
        InvokeResponseBody::Raw(_) => panic!("The reply is not text"),
    }
}

/// A copy with one saved setting, opened for the first goal.
struct Copied {
    f: Fixture,
    entries: Entries,
    entry: Uuid,
    request: Uuid,
    saved: Value,
    bytes: Vec<u8>,
    original: std::path::PathBuf,
}

impl Copied {
    fn new() -> Self {
        let f = Fixture::new();
        let entries = Entries::default();
        let entry = f.open(&entries, f.first);
        let request = Uuid::new_v4();
        let create = change(entry, f.first, "initial", request, criteria());
        let saved = json!(f.change(&entries, create).unwrap().snapshot);
        drop(entries);
        let bytes = fs::read(f.record_path(f.first)).unwrap();
        let held = copy_the_profile(&f);
        let original = held.join(f.record_path(f.first).file_name().unwrap());
        let entries = Entries::default();
        let entry = f.open(&entries, f.first);
        Self {
            f,
            entries,
            entry,
            request,
            saved,
            bytes,
            original,
        }
    }

    fn read(&self) -> Value {
        let receipt = self
            .f
            .read(&self.entries, self.entry, self.f.first)
            .unwrap();
        released(&self.f, &self.entries, &receipt)
    }

    fn change(&self, revision: &str, request: Uuid, values: Value) -> Result<Value, CriteriaError> {
        let input = change(self.entry, self.f.first, revision, request, values);
        let receipt = self.f.change(&self.entries, input)?;
        Ok(released(&self.f, &self.entries, &receipt))
    }

    fn assert_nothing_changed(&self) {
        assert_eq!(
            fs::read(self.f.record_path(self.f.first)).unwrap(),
            self.bytes
        );
        assert_eq!(fs::read(&self.original).unwrap(), self.bytes);
    }
}

#[test]
fn a_copied_profile_shows_its_criteria_only_for_reading() {
    let copy = Copied::new();
    let mut expected = copy.saved.clone();
    expected["criteria"] = Value::Null;
    expected["copiedCriteria"] = criteria();
    assert_eq!(copy.read(), expected);
    let revision = copy.saved["revision"].as_str().unwrap();
    // The request which saved the original confirms nothing in the copy.
    for values in [criteria(), Value::Null] {
        assert_eq!(
            copy.change("initial", copy.request, values).err(),
            Some(CriteriaError::Stale)
        );
    }
    // A request made before anything was saved must not take the place of it.
    assert_eq!(
        copy.change("initial", Uuid::new_v4(), criteria()).err(),
        Some(CriteriaError::Stale)
    );
    assert_eq!(
        copy.change(revision, copy.request, criteria()).err(),
        Some(CriteriaError::Stale)
    );
    copy.assert_nothing_changed();
}

#[test]
fn a_copied_setting_is_replaced_once_and_the_original_stays() {
    for values in [criteria(), Value::Null] {
        let copy = Copied::new();
        let revision = copy.saved["revision"].as_str().unwrap();
        // Another window which read the same copied record loses without a write.
        let other = Entries::default();
        let other_entry = copy.f.open(&other, copy.f.first);
        let held = copy.f.read(&other, other_entry, copy.f.first).unwrap();
        let request = Uuid::new_v4();
        let next = copy.change(revision, request, values.clone()).unwrap();
        assert_eq!(next["criteria"], values);
        assert!(next.get("copiedCriteria").is_none());
        assert!(other.release_criteria(&copy.f.caller, &held).is_err());
        let late = change(
            other_entry,
            copy.f.first,
            revision,
            Uuid::new_v4(),
            criteria(),
        );
        assert_eq!(
            copy.f.change(&other, late).err(),
            Some(CriteriaError::Stale)
        );
        assert_eq!(copy.change(revision, request, values).unwrap(), next);
        assert_eq!(fs::read(&copy.original).unwrap(), copy.bytes);

        let reopened = Entries::default();
        let entry = copy.f.open(&reopened, copy.f.first);
        let read = copy.f.read(&reopened, entry, copy.f.first).unwrap();
        assert_eq!(released(&copy.f, &reopened, &read), next);
    }
}

#[test]
fn a_copy_of_a_removal_keeps_its_revision_and_accepts_new_criteria() {
    let copy = Copied::new();
    let revision = copy.saved["revision"].as_str().unwrap();
    let removed = copy.change(revision, Uuid::new_v4(), Value::Null).unwrap();
    // A second copy, of the profile which now holds only the removal.
    let first = copy.f.caller.profile.with_extension("first");
    fs::rename(copy.f.caller.profile.with_extension("held"), first).unwrap();
    copy_the_profile(&copy.f);
    let entries = Entries::default();
    let entry = copy.f.open(&entries, copy.f.first);
    let read = copy.f.read(&entries, entry, copy.f.first).unwrap();
    assert_eq!(released(&copy.f, &entries, &read), removed);
    let delayed = change(entry, copy.f.first, "initial", Uuid::new_v4(), criteria());
    assert_eq!(
        copy.f.change(&entries, delayed).err(),
        Some(CriteriaError::Stale)
    );
    let revision = removed["revision"].as_str().unwrap();
    let save = change(entry, copy.f.first, revision, Uuid::new_v4(), criteria());
    let saved = copy.f.change(&entries, save).unwrap();
    assert_eq!(json!(saved.snapshot)["criteria"], criteria());
}

#[test]
fn a_copy_still_refuses_damaged_foreign_and_later_records_without_a_change() {
    let copy = Copied::new();
    let path = copy.f.record_path(copy.f.first);
    let record: Value = serde_json::from_slice(&copy.bytes).unwrap();
    let edited = |pointer: &str, value: Value| {
        let mut record = record.clone();
        *record.pointer_mut(pointer).unwrap() = value;
        serde_json::to_vec(&record).unwrap()
    };
    let mut later = record.clone();
    later["version"] = json!(2);
    later["addedLater"] = json!(true);
    for (bytes, refusal) in [
        (serde_json::to_vec(&later).unwrap(), CriteriaError::Later),
        (edited("/version", json!(2)), CriteriaError::Later),
        (edited("/version", json!(0)), CriteriaError::Unreadable),
        (
            edited("/snapshot/goalId", json!(copy.f.second.to_string())),
            CriteriaError::Unreadable,
        ),
        (
            edited("/goalCreatedAt", json!("2000-01-01T00:00:00.000Z")),
            CriteriaError::Unreadable,
        ),
        (
            edited("/snapshot/criteria/canton", json!("XX")),
            CriteriaError::Unreadable,
        ),
        (b"{".to_vec(), CriteriaError::Unreadable),
    ] {
        fs::write(&path, &bytes).unwrap();
        assert_eq!(
            copy.f.read(&copy.entries, copy.entry, copy.f.first).err(),
            Some(refusal)
        );
        let revision = copy.saved["revision"].as_str().unwrap();
        assert_eq!(
            copy.change(revision, Uuid::new_v4(), Value::Null).err(),
            Some(refusal)
        );
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
}

#[test]
fn a_renumbered_disk_still_tells_another_folder_apart() {
    let f = Fixture::new();
    let entries = Entries::default();
    let entry = f.open(&entries, f.first);
    let create = change(entry, f.first, "initial", Uuid::new_v4(), criteria());
    f.change(&entries, create).unwrap();
    let path = f.record_path(f.first);
    record_other_numbers(&path, renumber);
    let read = f.read(&entries, entry, f.first).unwrap();
    assert_eq!(released(&f, &entries, &read)["criteria"], criteria());

    let elsewhere = record_other_numbers(&path, |profile| {
        profile["inode"] = json!(profile["inode"].as_u64().unwrap() + 1);
    });
    let read = f.read(&entries, entry, f.first).unwrap();
    let reply = released(&f, &entries, &read);
    assert_eq!(reply["criteria"], Value::Null);
    assert_eq!(reply["copiedCriteria"], criteria());
    assert_eq!(fs::read(&path).unwrap(), elsewhere);
}
