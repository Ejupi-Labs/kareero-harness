use super::*;
use crate::application_actions;
use ::controlled_portal::OwnedFixtureCredential;
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

struct ReceiverProcess(Child);
impl Drop for ReceiverProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn tool(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("tools")
        .join(name)
}

fn start_receiver(state: &Path) -> ReceiverProcess {
    let child = Command::new("python")
        .args(["-B", "-u"])
        .arg(tool("controlled_application_portal.py"))
        .args(["serve", "--state"])
        .arg(state)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let mut owned = ReceiverProcess(child);
    let stdout = owned.0.stdout.take().unwrap();
    let (send, receive) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut line = String::new();
        let ready = BufReader::new(stdout).read_line(&mut line).is_ok()
            && line.trim() == "Controlled test portal ready";
        let _ = send.send(ready);
    });
    assert_eq!(
        receive.recv_timeout(Duration::from_secs(8)),
        Ok(true),
        "controlled receiver did not announce readiness"
    );
    reader.join().unwrap();
    owned
}

#[test]
#[ignore = "uses a disposable paired HTTPS receiver and a generated Windows credential"]
fn windows_vault_and_paired_https_receiver_resume_the_original_human_checkpoint() {
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("profile");
    let state = temp.path().join("receiver");
    std::fs::create_dir(&profile).unwrap();
    let port = TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut pair = Command::new("python");
    pair.arg("-B")
        .arg(tool("controlled_application_portal.py"))
        .args(["pair", "--profile"])
        .arg(&profile)
        .arg("--state")
        .arg(&state)
        .args(["--port", &port.to_string(), "--require-checkpoint"]);
    if let Some(openssl) = std::env::var_os("KAREERO_TEST_OPENSSL") {
        pair.arg("--openssl").arg(openssl);
    }
    assert!(
        pair.stdout(Stdio::null()).status().unwrap().success(),
        "controlled pairing failed"
    );
    let portal = ControlledPortal::open(&profile).unwrap();
    let (approval, credential) = approved_fixture(&profile, &portal);
    let b = credential.binding();
    let rejected = ApprovedPortalAction::test_fixture(
        b.attempt_id(),
        b.preview_id(),
        b.payload_sha256(),
        &uuid::Uuid::new_v4().to_string(),
    );
    use tauri::async_runtime::block_on as run;
    let receiver = start_receiver(&state);
    assert!(matches!(
        run(approved_portal_checkpoint(
            &profile,
            &rejected,
            &portal,
            Action::SetUp
        )),
        Err(Failure::ApprovalMismatch)
    ));
    assert_eq!(
        run(approved_portal_checkpoint(
            &profile,
            &approval,
            &portal,
            Action::Check
        ))
        .unwrap()
        .state,
        State::Unregistered
    );
    assert_eq!(
        run(approved_portal_checkpoint(
            &profile,
            &approval,
            &portal,
            Action::SetUp
        ))
        .unwrap()
        .state,
        State::Enrolled
    );
    assert_eq!(
        run(approved_portal_checkpoint(
            &profile,
            &approval,
            &portal,
            Action::Use
        ))
        .unwrap()
        .state,
        State::HumanStepRequired
    );
    drop(receiver);
    drop(portal);
    let _reopened = start_receiver(&state);
    let portal = ControlledPortal::open(&profile).unwrap();
    let observation = run(approved_portal_checkpoint(
        &profile,
        &approval,
        &portal,
        Action::Check,
    ))
    .unwrap();
    assert_eq!(observation.attempt_id, b.attempt_id());
    assert_eq!(observation.preview_id, b.preview_id());
    assert_eq!(observation.state, State::HumanStepRequired);
    let mut operator = Command::new("python")
        .arg("-B")
        .arg(tool("controlled_portal_checkpoints.py"))
        .arg("--state")
        .arg(&state)
        .args(["--attempt-id", b.attempt_id()])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    operator
        .stdin
        .take()
        .unwrap()
        .write_all(b"confirm\n")
        .unwrap();
    assert!(
        operator.wait().unwrap().success(),
        "explicit operator confirmation failed"
    );
    assert_eq!(
        run(approved_portal_checkpoint(
            &profile,
            &approval,
            &portal,
            Action::Check
        ))
        .unwrap()
        .state,
        State::Ready
    );
    let db = rusqlite::Connection::open_with_flags(
        state.join("applications.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let submissions: i64 = db
        .query_row("SELECT COUNT(*) FROM received", [], |row| row.get(0))
        .unwrap();
    assert_eq!(submissions, 0);
    drop(db);
    let (cancelled, unused) = approved_fixture(&profile, &portal);
    assert_eq!(
        run(approved_portal_checkpoint(
            &profile,
            &cancelled,
            &portal,
            Action::SetUp
        ))
        .unwrap()
        .state,
        State::Enrolled
    );
    application_actions::stop(&profile, cancelled.attempt_id(), cancelled.preview_id()).unwrap();
    assert!(matches!(
        run(approved_portal_checkpoint(
            &profile,
            &cancelled,
            &portal,
            Action::Use
        )),
        Err(Failure::ApprovalMismatch)
    ));
    let current = run(portal.checkpoint_request(
        reqwest::Method::GET,
        cancelled.attempt_id(),
        "status",
        None,
    ))
    .unwrap();
    assert_eq!(
        current.get("state").and_then(Value::as_str),
        Some("enrolled")
    );
    unused.remove_and_check().unwrap();
    credential.remove_and_check().unwrap();
}

fn approved_fixture(
    profile: &Path,
    portal: &ControlledPortal,
) -> (ApprovedPortalAction, OwnedFixtureCredential) {
    let id = || uuid::Uuid::new_v4().to_string();
    let packet = application_actions::PacketMaterial {
        goal_title: "Synthetic test goal".into(),
        version_number: 1,
        goal_id: id(),
        vacancy_id: id(),
        packet_version: id(),
        role: "Synthetic portal role".into(),
        source: "Controlled test fixture".into(),
        observed_at: "2026-12-01T10:00:00Z".into(),
        text: [vec!["Synthetic CV".into()], vec!["Synthetic letter".into()]],
        bytes: [
            b"owned CV fixture".to_vec(),
            b"owned cover letter fixture".to_vec(),
        ],
    };
    let form = application_actions::ApplicationForm {
        name: "Test Candidate".into(),
        reply_address: "candidate@example.invalid".into(),
        message: "Controlled fixture".into(),
    };
    let review = application_actions::build_review(packet, form, portal).unwrap();
    let record = application_actions::approve(profile, &review).unwrap();
    let approval =
        application_actions::approved(profile, &record.attempt_id, &record.preview_id).unwrap();
    let b = Binding::from_approved_parts(
        approval.attempt_id(),
        approval.preview_id(),
        approval.payload_sha256(),
        approval.destination_id(),
    )
    .unwrap();
    (
        approval,
        OwnedFixtureCredential::for_fresh_attempt(b).unwrap(),
    )
}
