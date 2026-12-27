use super::*;
use serde_json::json;

fn proposal() -> Value {
    json!({
        "schema": 1, "name": "Workshop openings", "publisher": "Kareero",
        "platform": "Workshop openings", "version": 1, "capability": "preview_examples",
        "fields": {"id":"id","title":"title","employer":"employer","location":"location","status":"status"}
    })
}

fn sample(state: &str, with_item: bool) -> String {
    let items = if with_item {
        json!([{"id":"private-synthetic-example","title":"Example job","employer":"Example employer",
                "location":"Example city","status":"open"}])
    } else {
        json!([])
    };
    json!({"pages":[{"state":state,"items":items}]}).to_string()
}

fn save(mode: &str, role: &str) -> Value {
    let expected = proposal();
    let trial = if mode == "create" {
        json!({"mode":mode,"name":"Workshop openings","pages":sample("complete", true)})
    } else {
        json!({"mode":mode,"definition":expected.to_string(),"pages":sample("complete", true)})
    };
    json!({"operation":"save","trial":trial,"expected":expected,"role":role})
}

fn run(profile: &Path, input: Value) -> Value {
    let call = InvokeBody::Json(json!({"input":input}));
    let reply = match Request::parse("main", &call) {
        Ok(request) => request.execute(profile),
        Err(failure) => failure,
    };
    serde_json::to_value(reply).unwrap()
}

#[test]
fn trial_only_saves_the_original_complete_definition_and_no_samples() {
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("profile");
    let list = json!({"operation":"list"});
    assert_eq!(
        run(&profile, list.clone()),
        json!({"state":"listed","entries":[]})
    );
    assert!(!profile.exists());
    let original = save("create", "Research");
    for mutation in [
        ("expected", json!(null)),
        ("role", json!(" surrounding space ")),
        ("role", json!("invalid\nrole")),
        ("role", json!("é".repeat(81))),
        (
            "trial",
            json!({"mode":"create","name":"Workshop openings","pages":sample("complete",false)}),
        ),
        (
            "trial",
            json!({"mode":"create","name":"Workshop openings","pages":sample("more",true)}),
        ),
        (
            "trial",
            json!({"mode":"create","name":"Workshop openings","pages":"not a trial"}),
        ),
        (
            "trial",
            json!({"mode":"create","name":"Different source","pages":sample("complete",true)}),
        ),
        ("mode", json!("create")),
    ] {
        let mut input = original.clone();
        input[mutation.0] = mutation.1;
        assert_eq!(run(&profile, input), json!({"state":"invalid"}));
    }
    assert!(!profile.exists());

    let saved = run(&profile, original.clone());
    assert_eq!(saved["state"], "saved");
    assert_eq!(saved["created"], true);
    let entry = saved["entry"].clone();
    assert_eq!(entry["definition"], proposal());
    assert_eq!(entry["mode"], "create");
    assert_eq!(entry["role"], "Research");
    assert_eq!(
        run(&profile, original),
        json!({"state":"saved","entry":entry,"created":false})
    );
    let supplied = run(&profile, save("supplied", "Research"))["entry"].clone();
    assert_eq!(supplied["mode"], "supplied");
    assert_ne!(supplied["id"], entry["id"]);
    let cold = run(&profile, list);
    let entries = cold["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries.contains(&entry) && entries.contains(&supplied));
    let bytes = fs::read(profile.join(FILE)).unwrap();
    assert!(
        !bytes
            .windows(b"private-synthetic-example".len())
            .any(|part| part == b"private-synthetic-example")
    );
    assert_eq!(
        run(&profile, json!({"operation":"open","entry":entry})),
        json!({"state":"opened","entry":entry})
    );
    assert_eq!(fs::read(profile.join(FILE)).unwrap(), bytes);
}

#[test]
fn removal_checks_every_field_and_cannot_retire_a_recreated_entry() {
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("profile");
    let input = save("supplied", "Research");
    let entry = run(&profile, input.clone())["entry"].clone();
    let neighbor = run(&profile, save("supplied", "Other"))["entry"].clone();
    let before = fs::read(profile.join(FILE)).unwrap();
    let mut crossed = entry.clone();
    crossed["role"] = neighbor["role"].clone();
    let other_profile = directory.path().join("unopened-profile");
    for operation in ["open", "remove"] {
        assert_eq!(
            run(&profile, json!({"operation":operation,"entry":crossed})),
            json!({"state":"stale"})
        );
        assert_eq!(
            run(&other_profile, json!({"operation":operation,"entry":entry})),
            json!({"state":"stale"})
        );
        assert!(!other_profile.exists());
    }
    assert_eq!(fs::read(profile.join(FILE)).unwrap(), before);
    assert_eq!(
        run(&profile, json!({"operation":"remove","entry":entry})),
        json!({"state":"removed","id":entry["id"]})
    );
    let replacement = run(&profile, input)["entry"].clone();
    assert_ne!(replacement["id"], entry["id"]);
    assert_eq!(
        run(&profile, json!({"operation":"remove","entry":entry})),
        json!({"state":"stale"})
    );
    assert_eq!(
        run(&profile, json!({"operation":"open","entry":neighbor}))["state"],
        "opened"
    );
    assert_eq!(
        run(&profile, json!({"operation":"open","entry":replacement}))["state"],
        "opened"
    );
}

#[test]
fn closed_admission_and_unknown_store_leave_the_profile_untouched() {
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("profile");
    let list = InvokeBody::Json(json!({"input":{"operation":"list"}}));
    assert!(Request::parse("secondary", &list).is_err());
    assert!(Request::parse("main", &InvokeBody::Raw(Vec::new())).is_err());
    for body in [
        json!({"input":{"operation":"list"},"extra":null}),
        json!({"input":[{"operation":"list"}]}),
    ] {
        assert!(Request::parse("main", &InvokeBody::Json(body)).is_err());
    }
    fs::create_dir(&profile).unwrap();
    fs::write(profile.join(FILE), b"unrecognized profile file").unwrap();
    for input in [json!({"operation":"list"}), save("supplied", "")] {
        assert_eq!(run(&profile, input), json!({"state":"unavailable"}));
    }
    assert_eq!(
        fs::read(profile.join(FILE)).unwrap(),
        b"unrecognized profile file"
    );
}

#[cfg(unix)]
#[test]
fn a_linked_profile_or_store_never_opens_or_creates_a_library() {
    use std::os::unix::fs::symlink;
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("profile");
    let other = directory.path().join("other");
    fs::create_dir(&other).unwrap();
    symlink(&other, &profile).unwrap();
    assert_eq!(
        run(&profile, save("create", "")),
        json!({"state":"unavailable"})
    );
    assert!(!other.join(FILE).exists());
    fs::remove_file(&profile).unwrap();
    fs::create_dir(&profile).unwrap();
    fs::write(other.join(FILE), b"do not touch").unwrap();
    symlink(other.join(FILE), profile.join(FILE)).unwrap();
    assert_eq!(
        run(&profile, json!({"operation":"list"})),
        json!({"state":"unavailable"})
    );
    assert_eq!(fs::read(other.join(FILE)).unwrap(), b"do not touch");
}

#[test]
fn matching_saves_share_one_identity_and_distinct_saves_stop_at_capacity() {
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("profile");
    let input = save("supplied", "Original role");
    let start = std::sync::Barrier::new(2);
    // Both workers dispatch existing exact wire input to the same profile.
    let (first, second) = std::thread::scope(|scope| {
        let one = scope.spawn(|| {
            start.wait();
            run(&profile, input.clone())
        });
        let two = scope.spawn(|| {
            start.wait();
            run(&profile, input.clone())
        });
        (one.join().unwrap(), two.join().unwrap())
    });
    assert!(first["state"] == "saved" || second["state"] == "saved");
    for reply in [&first, &second] {
        assert!(matches!(
            reply["state"].as_str(),
            Some("saved" | "unavailable")
        ));
    }
    let listed = run(&profile, json!({"operation":"list"}));
    let only = listed["entries"].as_array().unwrap();
    assert_eq!(only.len(), 1);
    for reply in [first, second] {
        if reply["state"] == "saved" {
            assert_eq!(reply["entry"], only[0]);
        }
    }
    for index in 1..100 {
        assert_eq!(
            run(&profile, save("supplied", &format!("Role {index}")))["created"],
            true
        );
    }
    let duplicate = run(&profile, input);
    assert_eq!(duplicate["state"], "saved");
    assert_eq!(duplicate["created"], false);
    assert_eq!(
        run(&profile, save("supplied", "Overflow")),
        json!({"state":"full"})
    );
}

#[test]
fn a_busy_writer_refuses_without_creating_a_second_entry() {
    let directory = tempfile::tempdir().unwrap();
    let profile = directory.path().join("profile");
    assert_eq!(run(&profile, save("create", ""))["state"], "saved");
    let before = fs::read(profile.join(FILE)).unwrap();
    let connection = rusqlite::Connection::open(profile.join(FILE)).unwrap();
    connection.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(
        run(&profile, save("supplied", "")),
        json!({"state":"unavailable"})
    );
    connection.execute_batch("ROLLBACK").unwrap();
    connection.close().unwrap();
    assert_eq!(fs::read(profile.join(FILE)).unwrap(), before);
}

#[test]
fn corrupted_definition_or_schema_is_never_repaired_or_partially_listed() {
    for schema in [false, true] {
        let directory = tempfile::tempdir().unwrap();
        let profile = directory.path().join("profile");
        let entry = run(&profile, save("create", ""))["entry"].clone();
        assert_eq!(
            run(&profile, save("supplied", "Neighbor"))["state"],
            "saved"
        );
        let connection = rusqlite::Connection::open(profile.join(FILE)).unwrap();
        if schema {
            connection
                .execute_batch("CREATE TABLE unexpected (example TEXT)")
                .unwrap();
        } else {
            let mut changed = proposal();
            changed["publisher"] = json!("Someone else");
            let changed = read_definition(&changed).unwrap();
            connection
                .execute(
                    "UPDATE definitions SET definition=?1 WHERE id=?2",
                    rusqlite::params![definition_json(&changed), entry["id"].as_str().unwrap()],
                )
                .unwrap();
        }
        connection.close().unwrap();
        let before = fs::read(profile.join(FILE)).unwrap();
        for input in [
            json!({"operation":"list"}),
            json!({"operation":"open","entry":entry}),
            json!({"operation":"remove","entry":entry}),
            save("supplied", "Uncommitted"),
        ] {
            assert_eq!(run(&profile, input), json!({"state":"unavailable"}));
        }
        assert_eq!(fs::read(profile.join(FILE)).unwrap(), before);
    }
}
