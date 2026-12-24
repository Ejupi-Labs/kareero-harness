use super::*;
use crate::{
    goal_store::GoalStore,
    goals::CreateGoalInput,
    manual_listings::{LinkListing, ListingStore, ReviewedListing},
    profile_facts::{ConfirmationInput, ConfirmationResult, normalize},
};
use rusqlite::{Connection, params};

fn id() -> String {
    Uuid::new_v4().to_string()
}

fn entered_review(dir: &Path) -> (PacketReviews, PacketPreview) {
    let goal = GoalStore::new(dir)
        .create_goal(CreateGoalInput {
            id: id(),
            title: "Laboratory work".into(),
            aim: None,
        })
        .unwrap();
    let listings = ListingStore::new(dir);
    let listing = listings
        .save(ReviewedListing {
            listing_id: id(),
            title: "Research assistant".into(),
            employer: Some("Linden Lab".into()),
            excerpt: Some("Work on site in Lausanne.".into()),
            url: "https://jobs.example.invalid/roles/sample".into(),
        })
        .unwrap();
    let vacancy = format!("manual:{}", listing.listing_id);
    listings
        .link(LinkListing {
            listing,
            goal_id: goal.id.clone(),
        })
        .unwrap();
    let input = normalize(ConfirmationInput {
        request_id: id(),
        fact_id: None,
        expected_revision: None,
        kind: "project".into(),
        contribution: "I recorded water quality measurements.".into(),
        source: "Field notebook".into(),
    })
    .unwrap();
    let ConfirmationResult::Committed { current_fact, .. } =
        ProfileFactStore::new(dir).confirm(input).unwrap()
    else {
        panic!("the contribution must be available before preparing a packet")
    };
    let choice = context(dir, scope(&goal.id, &vacancy))
        .unwrap()
        .postings
        .remove(0);
    let reviews = PacketReviews::default();
    let preview = reviews
        .preview(
            dir,
            PacketDraft {
                selection: choice.selection,
                base_version: 0,
                name: "A. Example".into(),
                contact: "applicant@example.invalid".into(),
                narrative: "I want to bring field measurements into a laboratory setting.".into(),
                narrative_approved: true,
                facts: vec![FactWording {
                    id: current_fact.id,
                    revision: current_fact.revision,
                    cv: current_fact.contribution.clone(),
                    letter: current_fact.contribution,
                    wording_approved: false,
                }],
            },
        )
        .unwrap();
    (reviews, preview)
}

fn entered_version(dir: &Path) -> PacketVersion {
    let (reviews, preview) = entered_review(dir);
    reviews.save(dir, preview.operation.unwrap()).unwrap()
}

#[test]
fn any_retained_manual_evidence_prevents_delivery_even_with_a_provider_label() {
    let home = tempfile::tempdir().unwrap();
    let saved = entered_version(home.path());
    let mut source = saved.reviewed.source;
    source.vacancy_id = id();
    source.provider = "Panta".into();
    source.reference_state = "saved".into();
    assert!(source.manual_observation.is_some());
    assert_eq!(
        require_delivery_evidence(&source).unwrap_err().code,
        "manual_listing_read_only"
    );
    source.manual_observation = None;
    source.reference_state = "entered".into();
    assert_eq!(
        require_delivery_evidence(&source).unwrap_err().code,
        "manual_listing_read_only"
    );
}

#[test]
fn an_entered_packet_reopens_from_its_own_facts_after_a_profile_edit() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let saved = entered_version(dir);
    let original = &saved.reviewed.facts[0];
    let change = normalize(ConfirmationInput {
        request_id: id(),
        fact_id: Some(original.id.clone()),
        expected_revision: Some(original.revision.clone()),
        kind: original.kind.clone(),
        contribution: "I recorded water quality and temperature.".into(),
        source: original.source.clone(),
    })
    .unwrap();
    assert!(matches!(
        ProfileFactStore::new(dir).confirm(change).unwrap(),
        ConfirmationResult::Committed { .. }
    ));
    assert_eq!(check(dir, &saved.operation).unwrap().as_ref(), Some(&saved));
    let context = context(
        dir,
        scope(&saved.operation.goal_id, &saved.operation.vacancy_id),
    )
    .unwrap();
    assert_eq!(context.history.len(), 1);
    assert_eq!(
        context.history[0].operation_id,
        saved.operation.operation_id
    );
    assert_ne!(context.facts[0].revision, original.revision);
}

#[test]
fn a_consistent_record_digest_cannot_substitute_unreviewed_manual_documents() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let original = entered_version(dir);
    let db = Connection::open(dir.join("application-packets.sqlite3")).unwrap();
    let changes: &[fn(&mut ReviewedPacket)] = &[
        |r| r.documents.letter[0].text = "A different employer".into(),
        |r| {
            r.documents.cv.pop().unwrap();
        },
        |r| r.draft.narrative_approved = false,
        |r| r.draft.facts[0].revision = id(),
        |r| r.facts[0].confirmed_at = "yesterday".into(),
        |r| r.facts.push(r.facts[0].clone()),
        |r| r.draft.selection.revision = "0".repeat(64),
        |r| r.draft.selection.goal_id = id(),
        |r| r.reviewed_at = "before review".into(),
        |r| {
            r.facts[0].contribution = "A different project.".into();
            r.draft.facts[0].wording_approved = false;
        },
    ];
    for change in changes {
        let mut changed = original.clone();
        change(&mut changed.reviewed);
        changed.operation.digest = evidence_digest(&changed.reviewed).unwrap();
        assert_eq!(
            db.execute(
                "UPDATE packet_versions SET record=?1 WHERE operation=?2",
                params![
                    serde_json::to_string(&changed).unwrap(),
                    changed.operation.operation_id
                ],
            )
            .unwrap(),
            1
        );
        assert!(check(dir, &changed.operation).is_err());
        assert!(
            context(
                dir,
                scope(&changed.operation.goal_id, &changed.operation.vacancy_id)
            )
            .is_err()
        );
    }
    assert_eq!(
        db.query_row("SELECT count(*) FROM packet_versions", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
}

const CLOSURES: &str = "application-packet-closures.sqlite3";

fn cold_close(dir: &Path, operation: &PacketOperation, expected: &ClosePacketSave) {
    use std::process::{Command, Stdio};
    let name = format!(
        "{}::recheck_unfinished_save_in_a_fresh_process",
        module_path!()
    );
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", name.split_once("::").unwrap().1])
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), &(operation, expected)).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed")
    );
}

#[test]
#[ignore = "Cold reader of a synthetic packet from the parent test"]
fn recheck_unfinished_save_in_a_fresh_process() {
    let (operation, expected): (PacketOperation, ClosePacketSave) =
        serde_json::from_reader(std::io::stdin().lock()).unwrap();
    let dir = std::env::current_dir().unwrap();
    assert_eq!(
        dir.parent().unwrap().canonicalize().unwrap(),
        std::env::temp_dir().canonicalize().unwrap()
    );
    assert_eq!(
        close_unfinished_save(&dir, operation.clone()).unwrap(),
        expected
    );
    let version = match expected {
        ClosePacketSave::Closed { .. } => None,
        ClosePacketSave::Saved { version } => Some(*version),
    };
    assert_eq!(check(&dir, &operation).unwrap(), version);
}

#[test]
fn close_before_the_first_commit_stops_even_a_previously_cloned_review() {
    use std::{sync::mpsc, time::Duration};
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let (reviews, preview) = entered_review(dir);
    let operation = preview.operation.unwrap();
    let closure = dir.join(CLOSURES);
    assert!(!dir.join("application-packets.sqlite3").exists());
    assert!(check(dir, &operation).unwrap().is_none());
    assert!(!closure.exists());
    let (reached, wait_reached) = mpsc::channel();
    let (resume, wait_resume) = mpsc::channel();
    let late_operation = operation.clone();
    let (closed, late) = std::thread::scope(|scope| {
        let reviews = &reviews;
        let writer = scope.spawn(move || {
            reviews.save_checked(dir, late_operation, || {
                reached.send(()).unwrap();
                wait_resume.recv_timeout(Duration::from_secs(10)).unwrap();
            })
        });
        wait_reached.recv_timeout(Duration::from_secs(10)).unwrap();
        let closed = close_unfinished_save(dir, operation.clone());
        resume.send(()).unwrap();
        (closed, writer.join().unwrap())
    });
    let expected = ClosePacketSave::Closed {
        operation: operation.clone(),
    };
    assert_eq!(closed.unwrap(), expected);
    assert_eq!(late.unwrap_err().code, "packet_save_closed");
    assert!(check(dir, &operation).unwrap().is_none());
    assert!(!dir.join("application-exports").exists());
    let bytes = std::fs::read(&closure).unwrap();
    cold_close(dir, &operation, &expected);
    assert_eq!(std::fs::read(&closure).unwrap(), bytes);
    let new_review = reviews.preview(dir, preview.reviewed.draft).unwrap();
    let new_operation = new_review.operation.unwrap();
    assert_ne!(new_operation.operation_id, operation.operation_id);
    assert_eq!(reviews.save(dir, new_operation).unwrap().version, 1);
    assert!(check(dir, &operation).unwrap().is_none());
    assert_eq!(close_unfinished_save(dir, operation).unwrap(), expected);
    assert_eq!(std::fs::read(&closure).unwrap(), bytes);
}

#[test]
fn close_after_commit_returns_the_original_without_creating_closure_storage() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let saved = entered_version(dir);
    let expected = ClosePacketSave::Saved {
        version: Box::new(saved.clone()),
    };
    let packet_path = dir.join("application-packets.sqlite3");
    let bytes = std::fs::read(&packet_path).unwrap();
    assert_eq!(
        close_unfinished_save(dir, saved.operation.clone()).unwrap(),
        expected
    );
    cold_close(dir, &saved.operation, &expected);
    assert!(!dir.join(CLOSURES).exists());
    assert_eq!(std::fs::read(&packet_path).unwrap(), bytes);
    let mut wrong = saved.operation.clone();
    wrong.digest = "0".repeat(64);
    assert!(close_unfinished_save(dir, wrong).is_err());
    let (_, other) = entered_review(dir);
    let mut wrong = other.operation.unwrap();
    wrong.operation_id = saved.operation.operation_id;
    wrong.digest = saved.operation.digest;
    assert_eq!(
        close_unfinished_save(dir, wrong).unwrap_err().code,
        "packet_conflict"
    );
    assert!(!dir.join(CLOSURES).exists());
    assert_eq!(std::fs::read(&packet_path).unwrap(), bytes);
}

#[test]
fn busy_packet_writer_cannot_be_bypassed_by_closure_and_earlier_versions_survive() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let first = entered_version(dir);
    let mut draft = first.reviewed.draft.clone();
    draft.base_version = 1;
    let reviews = PacketReviews::default();
    let operation = reviews.preview(dir, draft).unwrap().operation.unwrap();
    let packet_path = dir.join("application-packets.sqlite3");
    let writer = Connection::open(&packet_path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert!(close_unfinished_save(dir, operation.clone()).is_err());
    assert!(!dir.join(CLOSURES).exists());
    writer.execute_batch("ROLLBACK").unwrap();
    let second = reviews.save(dir, operation.clone()).unwrap();
    assert_eq!(second.version, 2);
    assert_eq!(
        close_unfinished_save(dir, operation).unwrap(),
        ClosePacketSave::Saved {
            version: Box::new(second)
        }
    );
    assert_eq!(check(dir, &first.operation).unwrap(), Some(first));
    assert!(!dir.join(CLOSURES).exists());
}

#[test]
fn malformed_scope_or_a_different_identity_cannot_close_a_save() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let (reviews, preview) = entered_review(dir);
    let operation = preview.operation.unwrap();
    let (_, other) = entered_review(dir);
    let mut foreign = other.operation.unwrap();
    foreign.operation_id = operation.operation_id.clone();
    foreign.digest = operation.digest.clone();
    for changed in [
        PacketOperation {
            goal_id: id(),
            ..operation.clone()
        },
        PacketOperation {
            vacancy_id: id(),
            ..operation.clone()
        },
        PacketOperation {
            vacancy_id: format!("manual:{}", id()),
            ..operation.clone()
        },
        PacketOperation {
            operation_id: "AA000000-0000-4000-8000-000000000000".into(),
            ..operation.clone()
        },
        PacketOperation {
            digest: "A".repeat(64),
            ..operation.clone()
        },
        PacketOperation {
            digest: "0".repeat(63),
            ..operation.clone()
        },
    ] {
        assert!(close_unfinished_save(dir, changed).is_err());
        assert!(!dir.join(CLOSURES).exists());
        assert!(!dir.join("application-packets.sqlite3").exists());
    }
    let expected = ClosePacketSave::Closed {
        operation: operation.clone(),
    };
    let wrong = PacketOperation {
        digest: "0".repeat(64),
        ..operation.clone()
    };
    assert_eq!(
        close_unfinished_save(dir, wrong.clone()).unwrap(),
        ClosePacketSave::Closed { operation: wrong }
    );
    assert_eq!(
        close_unfinished_save(dir, foreign.clone()).unwrap(),
        ClosePacketSave::Closed { operation: foreign }
    );
    assert_eq!(
        close_unfinished_save(dir, operation.clone()).unwrap(),
        expected
    );
    let bytes = std::fs::read(dir.join(CLOSURES)).unwrap();
    assert_eq!(
        reviews.save(dir, operation.clone()).unwrap_err().code,
        "packet_save_closed"
    );
    assert_eq!(std::fs::read(dir.join(CLOSURES)).unwrap(), bytes);
    assert!(check(dir, &operation).unwrap().is_none());
}

#[test]
fn closing_a_different_identity_cannot_suppress_the_original_live_save() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let (reviews, preview) = entered_review(dir);
    let operation = preview.operation.unwrap();
    let (_, other) = entered_review(dir);
    let foreign = PacketOperation {
        operation_id: operation.operation_id.clone(),
        digest: operation.digest.clone(),
        ..other.operation.unwrap()
    };
    let wrong = PacketOperation {
        digest: "0".repeat(64),
        ..operation.clone()
    };
    for other in [&wrong, &foreign] {
        assert_eq!(
            close_unfinished_save(dir, other.clone()).unwrap(),
            ClosePacketSave::Closed {
                operation: other.clone()
            }
        );
    }
    let bytes = std::fs::read(dir.join(CLOSURES)).unwrap();
    let saved = reviews.save(dir, operation.clone()).unwrap();
    assert_eq!(saved.version, 1);
    assert_eq!(
        close_unfinished_save(dir, operation).unwrap(),
        ClosePacketSave::Saved {
            version: Box::new(saved)
        }
    );
    for other in [wrong, foreign] {
        assert_eq!(
            close_unfinished_save(dir, other).unwrap_err().code,
            "packet_conflict"
        );
    }
    assert_eq!(std::fs::read(dir.join(CLOSURES)).unwrap(), bytes);
}

#[test]
fn damaged_closure_records_never_authorize_an_original_or_new_save() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let (reviews, preview) = entered_review(dir);
    let operation = preview.operation.unwrap();
    close_unfinished_save(dir, operation.clone()).unwrap();
    let closure = dir.join(CLOSURES);
    let db = Connection::open(&closure).unwrap();
    db.execute(
        "UPDATE closed_packet_operations SET digest=?1 WHERE operation=?2",
        params!["malformed", operation.operation_id],
    )
    .unwrap();
    assert!(close_unfinished_save(dir, operation.clone()).is_err());
    assert!(reviews.save(dir, operation.clone()).is_err());
    let fresh = reviews
        .preview(dir, preview.reviewed.draft)
        .unwrap()
        .operation
        .unwrap();
    assert!(close_unfinished_save(dir, fresh.clone()).is_err());
    assert!(reviews.save(dir, fresh.clone()).is_err());
    db.execute_batch("CREATE TABLE unrelated(note TEXT)")
        .unwrap();
    drop(db);
    let bytes = std::fs::read(&closure).unwrap();
    assert!(close_unfinished_save(dir, fresh.clone()).is_err());
    assert!(reviews.save(dir, fresh.clone()).is_err());
    assert!(check(dir, &operation).unwrap().is_none());
    assert!(check(dir, &fresh).unwrap().is_none());
    assert_eq!(std::fs::read(&closure).unwrap(), bytes);
}

#[test]
fn an_existing_empty_packet_database_is_not_a_proof_of_no_save() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let (_, preview) = entered_review(dir);
    let operation = preview.operation.unwrap();
    let packet = dir.join("application-packets.sqlite3");
    std::fs::File::create(&packet).unwrap();
    assert!(check(dir, &operation).is_err());
    assert!(close_unfinished_save(dir, operation).is_err());
    assert!(!dir.join(CLOSURES).exists());
    assert_eq!(std::fs::metadata(packet).unwrap().len(), 0);
}

#[cfg(unix)]
#[test]
fn closure_database_requires_a_private_original_regular_file() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let (reviews, preview) = entered_review(dir);
    let operation = preview.operation.unwrap();
    let closure = dir.join(CLOSURES);
    let other = dir.join("unrelated.sqlite3");
    std::fs::write(&other, b"other").unwrap();
    symlink(&other, &closure).unwrap();
    assert!(close_unfinished_save(dir, operation.clone()).is_err());
    assert!(reviews.save(dir, operation.clone()).is_err());
    assert_eq!(std::fs::read(&other).unwrap(), b"other");
    std::fs::remove_file(&closure).unwrap();
    std::fs::File::create(&closure).unwrap();
    std::fs::set_permissions(&closure, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(close_unfinished_save(dir, operation.clone()).is_err());
    assert_eq!(std::fs::metadata(&closure).unwrap().len(), 0);
    std::fs::remove_file(&closure).unwrap();
    close_unfinished_save(dir, operation.clone()).unwrap();
    let bytes = std::fs::read(&closure).unwrap();
    let link = dir.join("other-name.sqlite3");
    std::fs::hard_link(&closure, &link).unwrap();
    assert!(close_unfinished_save(dir, operation.clone()).is_err());
    assert!(reviews.save(dir, operation.clone()).is_err());
    std::fs::remove_file(link).unwrap();
    std::fs::set_permissions(&closure, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(close_unfinished_save(dir, operation.clone()).is_err());
    assert!(reviews.save(dir, operation.clone()).is_err());
    assert_eq!(std::fs::read(&closure).unwrap(), bytes);
}

#[cfg(target_os = "linux")]
#[test]
fn only_the_bundled_main_window_can_close_the_exact_packet_operation() {
    use serde_json::{Value, json};
    use std::process::Command;
    use tauri::{
        Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
        ipc::{CallbackFn, InvokeBody},
        test::{INVOKE_KEY, MockRuntime, get_ipc_response, mock_builder},
        webview::InvokeRequest,
    };
    const CHILD: &str = "KAREERO_SYNTHETIC_PACKET_CLOSURE_PROFILE";
    const COMMAND: &str = "close_unfinished_packet_save";
    const LOCAL: &str = "tauri://localhost";
    const DONE: &str = "Exact packet closure and main-window refusals checked.";
    let Some(directory) = std::env::var_os(CHILD) else {
        let temp = tempfile::tempdir().unwrap();
        let name = format!(
            "{}::only_the_bundled_main_window_can_close_the_exact_packet_operation",
            module_path!()
        );
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--show-output"])
            .env(CHILD, temp.path())
            .env("XDG_DATA_HOME", temp.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .any(|line| line == DONE)
        );
        return;
    };
    let directory = Path::new(&directory);
    let app = mock_builder()
        .invoke_handler(tauri::generate_handler![
            crate::packet_commands::close_unfinished_packet_save
        ])
        .build(tauri::generate_context!())
        .unwrap();
    let root = app.path().app_local_data_dir().unwrap();
    assert_eq!(root, directory.join(&app.config().identifier));
    let build = |label| {
        WebviewWindowBuilder::new(&app, label, WebviewUrl::App("index.html".into()))
            .data_directory(directory.join("synthetic-webview-data"))
            .build()
            .unwrap()
    };
    let main = build("main");
    let other = build("other");
    let invoke = |window: &WebviewWindow<MockRuntime>, url: &str, body| {
        get_ipc_response(
            window,
            InvokeRequest {
                cmd: COMMAND.into(),
                callback: CallbackFn(0),
                error: CallbackFn(1),
                url: url.parse().unwrap(),
                body: InvokeBody::Json(body),
                headers: Default::default(),
                invoke_key: INVOKE_KEY.into(),
            },
        )
        .map(|body| body.deserialize::<Value>().unwrap())
    };
    let (_, preview) = entered_review(&root);
    let op = preview.operation.unwrap();
    let exact = json!({"input":op});
    for (caller, url, body) in [
        (&other, LOCAL, exact.clone()),
        (&main, "https://example.invalid", exact.clone()),
        (&main, LOCAL, json!({"input":op, "path":"unrelated"})),
        (
            &main,
            LOCAL,
            json!({"input":{"goalId":op.goal_id,"vacancyId":op.vacancy_id,"operationId":op.operation_id,"digest":op.digest,"extra":null}}),
        ),
        (&main, LOCAL, json!({})),
    ] {
        assert!(invoke(caller, url, body).is_err());
        assert!(!root.join(CLOSURES).exists());
        assert!(!root.join("application-packets.sqlite3").exists());
    }
    assert_eq!(
        invoke(&main, LOCAL, exact.clone()).unwrap(),
        json!({"status":"closed","operation":op})
    );
    assert_eq!(
        invoke(&main, LOCAL, exact).unwrap(),
        json!({"status":"closed","operation":op})
    );
    assert!(check(&root, &op).unwrap().is_none());
    println!("{DONE}");
}

#[test]
#[ignore = "Child writer interrupted at a synthetic packet publication boundary"]
fn interrupt_unfinished_save_in_child() {
    let operation: PacketOperation = serde_json::from_reader(std::io::stdin().lock()).unwrap();
    let dir = std::env::current_dir().unwrap();
    close_unfinished_save(&dir, operation).unwrap();
    panic!("interruption boundary was not reached");
}

fn interrupt_close(dir: &Path, operation: &PacketOperation, stage: &str) {
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
        sync::mpsc,
        time::Duration,
    };
    let name = format!("{}::interrupt_unfinished_save_in_child", module_path!());
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            name.split_once("::").unwrap().1,
            "--nocapture",
        ])
        .current_dir(dir)
        .env("KAREERO_PACKET_TEST_INTERRUPTION", stage)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.take().unwrap(), operation).unwrap();
    let stdout = child.stdout.take().unwrap();
    let (send, receive) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line.contains("packet publication interruption reached") {
                let _ = send.send(());
                break;
            }
        }
    });
    let reached = receive.recv_timeout(Duration::from_secs(15));
    let killed = child.kill();
    let exit = child.wait().unwrap();
    reader.join().unwrap();
    assert!(reached.is_ok(), "child did not reach {stage}");
    killed.unwrap();
    assert!(!exit.success());
}

fn abandoned_publication_bytes(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with(".application-packet")
                .then(|| (name, std::fs::read(entry.path()).unwrap()))
        })
        .collect::<Vec<_>>();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
}

fn closed_rows(dir: &Path) -> Vec<(String, String, String, String)> {
    let path = dir.join(CLOSURES);
    if !path.exists() {
        return Vec::new();
    }
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut rows = db.prepare("SELECT operation,goal,vacancy,digest FROM closed_packet_operations ORDER BY operation,goal,vacancy,digest").unwrap();
    rows.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

#[test]
fn interrupted_first_packet_and_closure_publications_leave_other_manual_saves_available() {
    for stage in [
        "packet-created",
        "packet-journal",
        "packet-before-publication",
        "packet-published",
        "closure-created",
        "closure-journal",
        "closure-before-publication",
        "closure-published",
    ] {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path();
        let (reviews, preview) = entered_review(dir);
        let operation = preview.operation.unwrap();
        interrupt_close(dir, &operation, stage);
        let abandoned = abandoned_publication_bytes(dir);
        assert_eq!(abandoned.is_empty(), stage.ends_with("published"));
        let published = stage == "closure-published";
        let expected = if published {
            vec![(
                operation.operation_id.clone(),
                operation.goal_id.clone(),
                operation.vacancy_id.clone(),
                operation.digest.clone(),
            )]
        } else {
            Vec::new()
        };
        assert_eq!(closed_rows(dir), expected, "{stage}");
        assert!(check(dir, &operation).unwrap().is_none());
        if published {
            assert_eq!(
                reviews.save(dir, operation.clone()).unwrap_err().code,
                "packet_save_closed"
            );
            cold_close(
                dir,
                &operation,
                &ClosePacketSave::Closed {
                    operation: operation.clone(),
                },
            );
        } else {
            assert_eq!(reviews.save(dir, operation.clone()).unwrap().version, 1);
        }
        let (unrelated, new) = entered_review(dir);
        assert_eq!(
            unrelated.save(dir, new.operation.unwrap()).unwrap().version,
            1
        );
        assert_eq!(closed_rows(dir), expected);
        assert_eq!(abandoned_publication_bytes(dir), abandoned);
    }
}

#[test]
fn interrupted_closure_replacement_keeps_the_complete_previous_or_successor_set() {
    for stage in [
        "closure-created",
        "closure-journal",
        "closure-before-publication",
        "closure-published",
    ] {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path();
        let (earlier, old) = entered_review(dir);
        let old = old.operation.unwrap();
        close_unfinished_save(dir, old.clone()).unwrap();
        let before = closed_rows(dir);
        let saved = entered_version(dir);
        let version = VersionId {
            goal_id: saved.operation.goal_id.clone(),
            vacancy_id: saved.operation.vacancy_id.clone(),
            operation_id: saved.operation.operation_id.clone(),
        };
        let exported = crate::packet_export::export(dir, &version).unwrap();
        let earlier_cv = std::fs::read(&exported.cv).unwrap();
        let earlier_letter = std::fs::read(&exported.letter).unwrap();
        let (reviews, pending) = entered_review(dir);
        let pending = pending.operation.unwrap();
        interrupt_close(dir, &pending, stage);
        let abandoned = abandoned_publication_bytes(dir);
        assert_eq!(abandoned.is_empty(), stage.ends_with("published"));
        let mut expected = before;
        if stage == "closure-published" {
            expected.push((
                pending.operation_id.clone(),
                pending.goal_id.clone(),
                pending.vacancy_id.clone(),
                pending.digest.clone(),
            ));
            expected.sort();
            assert_eq!(
                reviews.save(dir, pending.clone()).unwrap_err().code,
                "packet_save_closed"
            );
            cold_close(
                dir,
                &pending,
                &ClosePacketSave::Closed {
                    operation: pending.clone(),
                },
            );
        } else {
            assert_eq!(reviews.save(dir, pending).unwrap().version, 1);
        }
        assert_eq!(closed_rows(dir), expected, "{stage}");
        assert_eq!(
            earlier.save(dir, old).unwrap_err().code,
            "packet_save_closed"
        );
        assert_eq!(check(dir, &saved.operation).unwrap(), Some(saved));
        assert_eq!(std::fs::read(&exported.cv).unwrap(), earlier_cv);
        assert_eq!(std::fs::read(&exported.letter).unwrap(), earlier_letter);
        assert_eq!(entered_version(dir).version, 1);
        assert_eq!(closed_rows(dir), expected);
        assert_eq!(abandoned_publication_bytes(dir), abandoned);
    }
}

#[test]
fn independent_closure_writers_preserve_both_distinct_tuples() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let (_, first) = entered_review(dir);
    let (_, second) = entered_review(dir);
    let first = first.operation.unwrap();
    let second = second.operation.unwrap();
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            start.wait();
            cold_close(
                dir,
                &first,
                &ClosePacketSave::Closed {
                    operation: first.clone(),
                },
            );
        });
        scope.spawn(|| {
            start.wait();
            cold_close(
                dir,
                &second,
                &ClosePacketSave::Closed {
                    operation: second.clone(),
                },
            );
        });
    });
    let mut expected = [first, second]
        .map(|op| (op.operation_id, op.goal_id, op.vacancy_id, op.digest))
        .to_vec();
    expected.sort();
    assert_eq!(closed_rows(dir), expected);
}
