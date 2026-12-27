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
        Some(request) => request.execute(profile),
        None => Reply::Invalid,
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
    assert!(Request::parse("secondary", &list).is_none());
    assert!(Request::parse("main", &InvokeBody::Raw(Vec::new())).is_none());
    for body in [
        json!({"input":{"operation":"list"},"extra":null}),
        json!({"input":[{"operation":"list"}]}),
    ] {
        assert!(Request::parse("main", &InvokeBody::Json(body)).is_none());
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

#[test]
fn the_original_entry_opens_in_a_fresh_process_without_recovering_sample_data() {
    use std::{
        io::Write,
        process::{Command, Stdio},
        time::{Duration, Instant},
    };

    let directory = tempfile::Builder::new()
        .prefix("source-library-cold-")
        .tempdir()
        .unwrap();
    let profile = directory.path().join("profile");
    let entry = run(&profile, save("create", "Research"))["entry"].clone();
    assert!(entry.is_object());
    let original = fs::read(profile.join(FILE)).unwrap();
    let name = module_path!().split_once("::").unwrap().1;
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("{name}::cold_source_library_reader"),
            "--ignored",
        ])
        .current_dir(directory.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let admission = serde_json::to_vec(&entry).unwrap();
    let sent = child.stdin.take().unwrap().write_all(&admission);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let output = child.wait_with_output().unwrap();
            assert!(
                sent.is_ok()
                    && status.success()
                    && std::str::from_utf8(&output.stdout).is_ok_and(|s| s.contains("1 passed"))
            );
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("The independent library reader did not retire within its fixture budget");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fs::read(profile.join(FILE)).unwrap(), original);
    assert_eq!(profile.read_dir().unwrap().count(), 1);
}

#[test]
#[ignore = "spawned only by the synthetic cold-library fixture"]
fn cold_source_library_reader() {
    use std::io::Read;

    let root = std::env::current_dir().unwrap();
    assert!(
        root.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| { name.starts_with("source-library-cold-") })
    );
    let mut input = Vec::new();
    std::io::stdin().take(4097).read_to_end(&mut input).unwrap();
    assert!(!input.is_empty() && input.len() <= 4096);
    let entry: Value = serde_json::from_slice(&input).unwrap();
    assert!(
        entry["definition"] == proposal()
            && entry["mode"] == "create"
            && entry["role"] == "Research"
    );
    let profile = root.join("profile");
    let listed = run(&profile, json!({"operation":"list"}));
    assert!(listed == json!({"state":"listed","entries":[entry]}));
    let opened = run(&profile, json!({"operation":"open","entry":entry}));
    assert!(opened == json!({"state":"opened","entry":entry}));
    let bytes = fs::read(profile.join(FILE)).unwrap();
    assert!(
        !bytes
            .windows(b"private-synthetic-example".len())
            .any(|part| part == b"private-synthetic-example")
    );
}
