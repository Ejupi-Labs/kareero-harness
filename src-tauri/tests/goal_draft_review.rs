use kareero_lib::{
    goal_draft_store::GoalDraftStore,
    goal_drafts::{ConfirmDraft, DraftCode, DraftStatus, ProposedGoal, SelectedDraft, parse},
    goal_store::GoalStore,
    goals::CreateGoalInput,
};
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;
use uuid::Uuid;

fn id() -> String {
    Uuid::new_v4().to_string()
}
fn proposed(request: &str, title: &str) -> ProposedGoal {
    parse(
        json!({"version":1,"requestId":request,"title":title,"aim":" a\r\nb "})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}
fn confirm(req: &str, goal: &str, title: &str) -> ConfirmDraft {
    ConfirmDraft {
        request_id: req.into(),
        goal_id: goal.into(),
        title: title.into(),
        aim: None,
    }
}
#[test]
fn rejects_malformed_oversized_unversioned_and_duplicate_stdin() {
    let key = id();
    let input = json!({"version":1,"title":"Goals","requestId":key}).to_string();
    for invalid in [
        vec![0xff],
        vec![b' '; 16385],
        b"[]".to_vec(),
        input
            .replace("\"version\":1", "\"version\":1,\"version\":1")
            .into_bytes(),
        input.replace("\"version\":1", "\"version\":2").into_bytes(),
        input.replace("Goals", " ").into_bytes(),
        input.replace(&key, "invalid").into_bytes(),
        input.replace("Goals", &"a".repeat(201)).into_bytes(),
        input
            .replace("\"version\":1", "\"version\":1,\"unexpected\":null")
            .into_bytes(),
    ] {
        assert_eq!(
            parse(&invalid[..]).err().unwrap().code,
            DraftCode::InvalidRequest
        );
    }
    assert!(parse(input.as_bytes()).is_ok());
}
#[test]
fn occupied_conflict_and_input_replay_never_replace_the_pending_draft() {
    let profile = tempdir().unwrap();
    let location = profile.path().join("unopened");
    let store = GoalDraftStore::new(&location);
    assert!(store.pending().unwrap().is_none());
    assert!(!location.exists());
    let key = id();
    let staged = store.stage(proposed(&key, " Research ")).unwrap();
    assert_eq!(staged.request_id, key);
    assert_ne!(staged.goal_id, key);
    assert_eq!(staged.title, "Research");
    assert_eq!(staged.aim.as_deref(), Some("a\nb"));
    assert_eq!(store.stage(proposed(&key, "Research")).unwrap(), staged);
    assert_eq!(
        store.stage(proposed(&key, "Engineer")).unwrap_err().code,
        DraftCode::RequestConflict
    );
    assert_eq!(
        store.stage(proposed(&id(), "Other")).unwrap_err().code,
        DraftCode::DraftPending
    );
    assert_eq!(store.pending().unwrap().unwrap(), staged);
    assert!(!location.join("goals.sqlite3").exists());
    let declined = store
        .decline(SelectedDraft {
            request_id: key.clone(),
            goal_id: staged.goal_id.clone(),
        })
        .unwrap();
    assert_eq!(declined.status, DraftStatus::Declined);
    assert_eq!(store.stage(proposed(&key, "Research")).unwrap(), declined);
    assert!(store.pending().unwrap().is_none());
    assert!(!location.join("goals.sqlite3").exists());
}
#[test]
fn confirmed_edited_fields_and_identity_survive_cold_reopen_and_conflicting_replay() {
    let profile = tempdir().unwrap();
    let root = profile.path();
    let store = GoalDraftStore::new(root);
    let unrelated = GoalStore::new(root)
        .create_goal(CreateGoalInput {
            id: id(),
            title: "Previous".into(),
            aim: None,
        })
        .unwrap();
    let key = id();
    let staged = store.stage(proposed(&key, "Original")).unwrap();
    let saved = store
        .confirm(confirm(&key, &staged.goal_id, " Edited "))
        .unwrap();
    assert_eq!(saved.status, DraftStatus::Confirmed);
    assert_eq!(saved.title, "Edited");
    assert_eq!(saved.aim, None);
    assert_eq!(
        GoalStore::new(root)
            .get_existing_goal(&staged.goal_id)
            .unwrap()
            .title,
        "Edited"
    );
    assert_eq!(
        GoalStore::new(root)
            .get_existing_goal(&unrelated.id)
            .unwrap(),
        unrelated
    );
    let reopened = GoalDraftStore::new(root);
    assert_eq!(reopened.lookup(&key).unwrap().unwrap(), saved);
    assert_eq!(reopened.stage(proposed(&key, "Original")).unwrap(), saved);
    assert_eq!(
        reopened
            .confirm(confirm(&key, &staged.goal_id, "Edited"))
            .unwrap(),
        saved
    );
    assert_eq!(
        reopened
            .confirm(confirm(&key, &staged.goal_id, "Loser"))
            .unwrap_err()
            .code,
        DraftCode::RequestConflict
    );
    assert_eq!(
        reopened
            .decline(SelectedDraft {
                request_id: key,
                goal_id: staged.goal_id
            })
            .unwrap_err()
            .code,
        DraftCode::RequestConflict
    );
    assert!(reopened.pending().unwrap().is_none());
}
#[test]
fn a_preexisting_goal_with_the_reserved_identity_never_confirms_the_proposal() {
    let profile = tempdir().unwrap();
    let store = GoalDraftStore::new(profile.path());
    let key = id();
    let staged = store.stage(proposed(&key, "Original")).unwrap();
    GoalStore::new(profile.path())
        .create_goal(CreateGoalInput {
            id: staged.goal_id.clone(),
            title: "Edited".into(),
            aim: None,
        })
        .unwrap();
    assert_eq!(
        store
            .confirm(confirm(&key, &staged.goal_id, "Edited"))
            .unwrap_err()
            .code,
        DraftCode::RequestConflict
    );
    assert_eq!(store.pending().unwrap().unwrap(), staged);
}
#[test]
fn two_confirmations_with_different_edits_produce_the_real_winner_only() {
    let profile = tempdir().unwrap();
    let store = GoalDraftStore::new(profile.path());
    let req = id();
    let row = store.stage(proposed(&req, "Original")).unwrap();
    let gate = std::sync::Barrier::new(2);
    let (gate, store, req, goal_id) = (&gate, &store, &req, &row.goal_id);
    let results = std::thread::scope(|s| {
        ["Data", "Design"]
            .into_iter()
            .map(|title| {
                s.spawn(move || {
                    gate.wait();
                    (title, store.confirm(confirm(req, goal_id, title)))
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .collect::<Vec<_>>()
    });
    let winners = results
        .iter()
        .filter(|(_, r)| r.is_ok())
        .collect::<Vec<_>>();
    assert_eq!(winners.len(), 1);
    let actual = store.lookup(req).unwrap().unwrap();
    assert_eq!(actual.title, winners[0].0);
    assert_eq!(
        GoalStore::new(profile.path())
            .get_existing_goal(&row.goal_id)
            .unwrap()
            .title,
        actual.title
    );
    for (_, loser) in results.into_iter().filter(|(_, r)| r.is_err()) {
        assert!(matches!(
            loser.unwrap_err().code,
            DraftCode::RequestConflict | DraftCode::Unavailable
        ));
    }
}
#[test]
fn normal_cli_rejects_bad_json_with_one_parseable_line() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let mut child = Command::new(env!("CARGO_BIN_EXE_kareero-cli"))
        .args(["setup", "draft-goal"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"{ ! }").unwrap();
    let result = child.wait_with_output().unwrap();
    assert_eq!(result.status.code(), Some(2));
    let stdout = std::str::from_utf8(&result.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(stdout).unwrap(),
        json!({"version":1,"status":"invalid_request"})
    );
}
#[test]
fn existing_zero_foreign_and_orphan_draft_files_are_not_reinitialized() {
    let profile = tempdir().unwrap();
    let store = GoalDraftStore::new(profile.path());
    let file = profile.path().join("goal-drafts.sqlite3");
    fs::write(&file, b"").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert!(store.pending().is_err());
    assert!(store.stage(proposed(&id(), "Title")).is_err());
    assert_eq!(fs::read(&file).unwrap(), Vec::<u8>::new());
    fs::write(&file, b"x").unwrap();
    assert!(store.pending().is_err());
    assert!(store.stage(proposed(&id(), "Title")).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"x");
    assert_eq!(fs::read_dir(profile.path()).unwrap().count(), 1);
    fs::remove_file(&file).unwrap();
    let sidecar = profile.path().join("goal-drafts.sqlite3-journal");
    fs::write(&sidecar, b"preserve").unwrap();
    assert!(store.pending().is_err());
    assert!(store.stage(proposed(&id(), "Title")).is_err());
    assert!(!file.exists());
    assert_eq!(fs::read(sidecar).unwrap(), b"preserve");
}

#[test]
fn two_stagers_and_competing_review_choices_preserve_the_single_winner() {
    let profile = tempdir().unwrap();
    let store = GoalDraftStore::new(profile.path());
    // Race the first creation of the draft database as well as the pending slot.
    let gate = std::sync::Barrier::new(2);
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| {
            gate.wait();
            store.stage(proposed(&id(), "One"))
        });
        let b = s.spawn(|| {
            gate.wait();
            store.stage(proposed(&id(), "Two"))
        });
        (a.join().unwrap(), b.join().unwrap())
    });
    let (win, lose) = if a.is_ok() { (a, b) } else { (b, a) };
    let winning = win.unwrap();
    assert_eq!(lose.unwrap_err().code, DraftCode::DraftPending);
    assert_eq!(store.pending().unwrap().unwrap(), winning);
    let (confirm, decline) = std::thread::scope(|s| {
        let a = s.spawn(|| {
            gate.wait();
            store.confirm(confirm(
                &winning.request_id,
                &winning.goal_id,
                "Final title",
            ))
        });
        let b = s.spawn(|| {
            gate.wait();
            store.decline(SelectedDraft {
                request_id: winning.request_id.clone(),
                goal_id: winning.goal_id.clone(),
            })
        });
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_ne!(confirm.is_ok(), decline.is_ok());
    let resolved = store.lookup(&winning.request_id).unwrap().unwrap();
    let goal = GoalStore::new(profile.path()).get_existing_goal(&winning.goal_id);
    if let Ok(receipt) = confirm {
        assert_eq!(resolved, receipt);
        assert_eq!(goal.unwrap().title, "Final title");
    } else {
        assert_eq!(resolved, decline.unwrap());
        assert_eq!(resolved.status, DraftStatus::Declined);
        assert_eq!(
            goal.unwrap_err().code,
            kareero_lib::goals::ErrorCode::GoalNotFound
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn executable_and_desktop_store_share_the_platform_profile_and_stable_final_receipt() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let disposable = tempdir().unwrap();
    let local = disposable.path().join("data");
    let app = local.join("com.ejupilabs.kareero");
    let key = id();
    let command = |input: Value| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_kareero-cli"))
            .args(["setup", "draft-goal"])
            .env("XDG_DATA_HOME", &local)
            .env("HOME", disposable.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.to_string().as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        let response: Value = serde_json::from_slice(&output.stdout).unwrap();
        (output.status.code().unwrap(), response)
    };
    let proposed =
        json!({"requestId":key,"title":" Computer science ","version":1,"aim":" Intern "});
    assert_eq!(
        command(json!({"version":1,"requestId":key,"title":" "})).0,
        2
    );
    assert!(!local.exists());
    let (exit, result) = command(proposed.clone());
    assert_eq!(exit, 0);
    assert_eq!(result["status"], "pending");
    assert_eq!(result["requestId"], key);
    let store = GoalDraftStore::new(&app);
    let staged = store.pending().unwrap().unwrap();
    assert_eq!(serde_json::to_value(&staged).unwrap(), result);
    assert_eq!(command(proposed.clone()).1, result);
    assert_eq!(
        command(json!({"requestId":id(),"title":"Other","version":1})).0,
        3
    );
    assert_eq!(
        command(json!({"requestId":key,"title":"Different","version":1})).0,
        4
    );
    assert!(!app.join("goals.sqlite3").exists());
    let confirmed = store
        .confirm(confirm(&key, &staged.goal_id, "Applied mathematics"))
        .unwrap();
    let (exit, replay) = command(proposed);
    assert_eq!(exit, 0);
    assert_eq!(replay, serde_json::to_value(&confirmed).unwrap());
    assert_eq!(
        GoalStore::new(&app)
            .get_existing_goal(&staged.goal_id)
            .unwrap()
            .title,
        "Applied mathematics"
    );
}
