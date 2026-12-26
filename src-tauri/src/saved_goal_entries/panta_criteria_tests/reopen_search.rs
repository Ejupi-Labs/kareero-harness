use super::{Caller, CriteriaError, Entries, GoalStore, Move, Unavailable, Uuid, change};
use crate::{
    goals::CreateGoalInput,
    vacancies::{KeepInput, ListInput, PrepareInput, ReadOutcome, ReviewInput, VacancyError},
    vacancy_service::VacancyService,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, os::unix::fs::PermissionsExt, process::Command};
use tauri::ipc::{InvokeResponseBody, IpcResponse};

const FIRST: &str = "5be14fe5-1bd0-40dd-a06c-a9e1edd31c8e";
const SECOND: &str = "8be14fe5-1bd0-40dd-a06c-a9e1edd31c8e";
const STAGE: &str = "KAREERO_CRITERIA_RESTART_FIXTURE_STAGE";
const OWNER: &str = "KAREERO_CRITERIA_RESTART_FIXTURE_OWNER";
const PREFIX: &str = "saved-search-visit-";

#[test]
fn saved_criteria_cross_processes_before_deliberate_search_and_after_removal() {
    let root = tempfile::Builder::new()
        .prefix(PREFIX)
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let owner = Uuid::new_v4().to_string();
    fs::write(root.path().join("challenge"), &owner).unwrap();
    let module = module_path!().split_once("::").unwrap().1;
    for stage in ["save", "reopen_and_confirm", "remove", "reopen_removed"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                &format!("{module}::visit_goal_in_a_separate_process"),
            ])
            .env(STAGE, stage)
            .env(OWNER, &owner)
            .current_dir(root.path())
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{stage}: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            fs::read_to_string(root.path().join("completed")).unwrap(),
            stage
        );
    }
}

fn open(entries: &Entries, caller: &Caller, goal: &str) -> Uuid {
    let entry = entries.begin_open().unwrap();
    let opened = entries
        .accept_goal(caller, entry, Uuid::parse_str(goal).unwrap())
        .unwrap();
    assert_eq!(opened.entry, Some(entry.to_string()));
    entry
}

fn exposed(reply: tauri::ipc::Response) -> Value {
    let InvokeResponseBody::Json(body) = reply.body().unwrap() else {
        panic!("expected a JSON IPC response");
    };
    serde_json::from_str(&body).unwrap()
}

fn read(entries: &Entries, caller: &Caller, entry: Uuid, goal: &str) -> Value {
    let receipt = entries
        .read_criteria(caller, json!({"entry": entry.to_string(), "goalId": goal}))
        .unwrap();
    exposed(entries.release_criteria(caller, &receipt).unwrap())
}

fn write(entries: &Entries, caller: &Caller, entry: Uuid, base: &Value, criteria: Value) -> Value {
    let request = Uuid::new_v4();
    let receipt = entries
        .change_criteria(
            caller,
            change(
                entry,
                Uuid::parse_str(base["goalId"].as_str().unwrap()).unwrap(),
                base["revision"].as_str().unwrap(),
                request,
                criteria.clone(),
            ),
        )
        .unwrap();
    let saved = exposed(entries.release_criteria(caller, &receipt).unwrap());
    assert_ne!(saved["revision"], base["revision"]);
    assert_eq!(saved["requestId"], request.to_string());
    assert_eq!(saved["criteria"], criteria);
    saved
}

fn first_criteria() -> Value {
    json!({"terms":"boulanger pâtissier", "canton":"VD", "location":"physical_ch", "internshipOnly":false})
}

fn other_criteria() -> Value {
    json!({"terms":"process operator", "canton":"ZH", "location":"remote_ch_eligible", "internshipOnly":true})
}

fn provider_entries_absent(profile: &std::path::Path) -> std::io::Result<bool> {
    for entry in fs::read_dir(profile)? {
        let name = entry?.file_name();
        let name = name.as_encoded_bytes();
        if name == b"swiss-listing-access"
            || name.starts_with(b".new-swiss-listing-access-")
            || name == b"request-budget.sqlite3"
            || matches!(
                name,
                b"request-budget.sqlite3-journal"
                    | b"request-budget.sqlite3-wal"
                    | b"request-budget.sqlite3-shm"
            )
        {
            return Ok(false);
        }
    }
    Ok(true)
}

#[test]
fn fresh_provider_inventory_refuses_unsafe_names_without_following_them() {
    let root = tempfile::tempdir().unwrap();
    let profile = root.path().join("profile");
    assert!(provider_entries_absent(&profile).is_err());
    fs::create_dir(&profile).unwrap();
    fs::write(profile.join("unrelated"), []).unwrap();
    assert!(provider_entries_absent(&profile).unwrap());
    for name in [
        "swiss-listing-access",
        ".new-swiss-listing-access-staged",
        "request-budget.sqlite3",
        "request-budget.sqlite3-journal",
        "request-budget.sqlite3-wal",
        "request-budget.sqlite3-shm",
    ] {
        let entry = profile.join(name);
        std::os::unix::fs::symlink(profile.join("missing"), &entry).unwrap();
        assert!(!provider_entries_absent(&profile).unwrap());
        fs::remove_file(&entry).unwrap();
        fs::write(&entry, []).unwrap();
        assert!(!provider_entries_absent(&profile).unwrap());
        fs::remove_file(&entry).unwrap();
        fs::create_dir(&entry).unwrap();
        assert!(!provider_entries_absent(&profile).unwrap());
        fs::remove_dir(&entry).unwrap();
    }
}

fn ledger_path(caller: &Caller) -> std::path::PathBuf {
    caller
        .profile
        .join("swiss-listing-access/request-budget.sqlite3")
}

fn ledger_digest(caller: &Caller) -> String {
    format!(
        "{:x}",
        Sha256::digest(fs::read(ledger_path(caller)).unwrap())
    )
}

fn count(caller: &Caller) -> i64 {
    Connection::open_with_flags(ledger_path(caller), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .unwrap()
        .query_row("SELECT count(*) FROM attempts", [], |row| row.get(0))
        .unwrap()
}

fn prepare_from_copy(
    service: &VacancyService,
    goal: &str,
    working: &Value,
) -> crate::vacancies::VacancyReview {
    // The form sends the same four editable fields as an ordinary search, omitting
    // the saved revision and request ID. This is the native input for that command.
    let mut input = working.clone();
    input["operation"] = json!("search");
    input["goalId"] = json!(goal);
    let request: PrepareInput = serde_json::from_value(input).unwrap();
    service.prepare(request).unwrap()
}

fn fixture_page() -> Value {
    let listing = |id: &str, location: &str| {
        json!({"id":id,"title":"Bakery intern","company":"Synthetic bakery",
            "location_class":location,"employment_type":"Internship","source_enabled":true,
            "source_id":"example-board","matched_posting_id":id,"source_url":"https://careers.example.org/opening",
            "matched_location":{"canton":"VD","basis":"observation","source_id":"example-board",
                "source_job_id":id,"source_url":"https://careers.example.org/opening"}})
    };
    json!({"count":null,"page_count":3,"limit":5,"offset":0,"has_more":false,"next_offset":null,
        "snapshot_at":"2026-10-10T00:00:00Z","query":"boulanger pâtissier",
        "interpreted_terms":["boulanger","pâtissier"],"query_truncated":false,
        "jobs":[listing("matches", "physical_ch"),listing("excluded", "remote_ch_eligible"),
                listing("unresolved", "ambiguous")]})
}

fn confirm_fixture(
    service: &VacancyService,
    input: ReviewInput,
) -> Result<ReadOutcome, VacancyError> {
    tauri::async_runtime::block_on(service.confirm_fixture(
        input,
        200,
        serde_json::to_vec(&fixture_page()).unwrap(),
    ))
}

fn assert_confirmed_search(caller: &Caller, review_id: &str) {
    let db =
        Connection::open_with_flags(ledger_path(caller), OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let (consent, operation, status, retry_at): (String, Vec<u8>, String, i64) = db
        .query_row(
            "SELECT consent,operation,state,retry_at FROM attempts",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(consent, review_id);
    assert_eq!(status, "finished");
    assert_eq!(retry_at, 0);
    let url = "https://withpanta.com/api/v1/jobs?q=boulanger+p%C3%A2tissier&limit=5&region=VD&engagement=internship";
    assert_eq!(operation, Sha256::digest(url.as_bytes()).to_vec());
    assert_eq!(count(caller), 1);
}

fn save(caller: &Caller) -> Value {
    for (goal, title) in [
        (FIRST, "Synthetic local bakery goal"),
        (SECOND, "Synthetic remote operations goal"),
    ] {
        GoalStore::new(&caller.profile)
            .create_goal(CreateGoalInput {
                id: goal.into(),
                title: title.into(),
                aim: Some("Private test aim".into()),
            })
            .unwrap();
    }
    let entries = Entries::default();
    let first = open(&entries, caller, FIRST);
    let initial = read(&entries, caller, first, FIRST);
    assert_eq!(
        initial,
        json!({"goalId":FIRST,"revision":"initial","requestId":null,"criteria":null})
    );
    let saved = write(&entries, caller, first, &initial, first_criteria());
    let second = open(&entries, caller, SECOND);
    let initial = read(&entries, caller, second, SECOND);
    assert_eq!(
        initial,
        json!({"goalId":SECOND,"revision":"initial","requestId":null,"criteria":null})
    );
    let other = write(&entries, caller, second, &initial, other_criteria());
    assert!(!caller.profile.join("swiss-listing-access").exists());
    assert!(provider_entries_absent(&caller.profile).unwrap());
    json!({"entry":first.to_string(),"first":saved,"second":other})
}

fn reopen_and_confirm(caller: &Caller, evidence: &mut Value) {
    let entries = Entries::default();
    let second = open(&entries, caller, SECOND);
    assert_eq!(read(&entries, caller, second, SECOND), evidence["second"]);
    let direct = open(&entries, caller, FIRST);
    assert_ne!(json!(direct.to_string()), evidence["entry"]);
    let parent = entries
        .transition(caller, direct, Move::OpenAgent, |root, goal| {
            crate::goal_agent::original_person_session(root, &goal.to_string())
                .map(|_| ())
                .map_err(|_| Unavailable)
        })
        .unwrap();
    let child = entries
        .transition(
            caller,
            Uuid::parse_str(&parent).unwrap(),
            Move::OpenSearch,
            |_, _| Ok(()),
        )
        .unwrap();
    let entry = Uuid::parse_str(&child).unwrap();
    assert_ne!(json!(entry.to_string()), evidence["entry"]);
    let saved = read(&entries, caller, entry, FIRST);
    assert_eq!(saved, evidence["first"]);
    assert_eq!(saved["criteria"], first_criteria());
    assert!(!caller.profile.join("swiss-listing-access").exists());

    assert!(provider_entries_absent(&caller.profile).unwrap());

    let service = VacancyService::new(&caller.profile);
    let mut working = saved["criteria"].clone();
    working["internshipOnly"] = json!(true);
    assert!(!ledger_path(caller).exists());
    let cancelled = prepare_from_copy(&service, FIRST, &working);
    assert!(provider_entries_absent(&caller.profile).unwrap());
    let initial_budget = ledger_digest(caller);
    assert_eq!(count(caller), 0);
    assert!(
        service
            .dismiss(ReviewInput {
                goal_id: FIRST.into(),
                review_id: cancelled.review_id.clone()
            })
            .unwrap()
    );
    assert!(provider_entries_absent(&caller.profile).unwrap());
    assert_eq!(
        confirm_fixture(
            &service,
            ReviewInput {
                goal_id: FIRST.into(),
                review_id: cancelled.review_id.clone()
            }
        )
        .unwrap_err()
        .code,
        "stale_review"
    );
    assert!(provider_entries_absent(&caller.profile).unwrap());
    assert_eq!(count(caller), 0);
    assert_eq!(ledger_digest(caller), initial_budget);

    let review = prepare_from_copy(&service, FIRST, &working);
    assert_ne!(review.review_id, cancelled.review_id);
    assert_eq!(review.operation, "search");
    assert_eq!(review.goal_id, FIRST);
    assert_eq!(review.provider, "Panta");
    assert_eq!(
        review
            .fields
            .iter()
            .map(|field| (field.name.as_str(), field.value.as_str()))
            .collect::<Vec<_>>(),
        [
            ("q", "boulanger pâtissier"),
            ("limit", "5"),
            ("region", "VD"),
            ("engagement", "internship")
        ]
    );
    assert_eq!(read(&entries, caller, entry, FIRST), saved);
    assert_eq!(ledger_digest(caller), initial_budget);
    assert!(provider_entries_absent(&caller.profile).unwrap());
    let confirmation = || ReviewInput {
        goal_id: FIRST.into(),
        review_id: review.review_id.clone(),
    };
    let outcome = confirm_fixture(&service, confirmation()).unwrap();
    assert_eq!(outcome.status, "partial");
    assert_eq!(outcome.leads.len(), 1);
    assert_eq!(outcome.leads[0].listing_id, "matches");
    assert_eq!(outcome.excluded, Some(1));
    assert_eq!(outcome.unresolved, Some(1));
    assert_eq!(outcome.unresolved_leads[0].reasons, ["workplace"]);
    assert_eq!(outcome.unresolved_leads[0].lead.listing_id, "unresolved");
    assert_confirmed_search(caller, &review.review_id);
    let settled_budget = ledger_digest(caller);
    assert_eq!(
        confirm_fixture(&service, confirmation()).unwrap_err().code,
        "stale_review"
    );
    assert!(
        service
            .list(ListInput {
                goal_id: FIRST.into()
            })
            .unwrap()
            .vacancies
            .is_empty()
    );
    let kept = service
        .keep(KeepInput {
            goal_id: FIRST.into(),
            read_id: outcome.read_id,
            listing_id: "matches".into(),
        })
        .unwrap();
    assert_eq!(read(&entries, caller, entry, FIRST), saved);
    working["canton"] = Value::Null;
    let replacement = write(&entries, caller, entry, &saved, working);
    let second = open(&entries, caller, SECOND);
    assert_eq!(read(&entries, caller, second, SECOND), evidence["second"]);
    assert_eq!(evidence["second"]["criteria"], other_criteria());
    assert_eq!(
        entries
            .read_criteria(
                caller,
                json!({"entry": second.to_string(), "goalId": FIRST})
            )
            .err(),
        Some(CriteriaError::Unavailable)
    );
    assert_eq!(ledger_digest(caller), settled_budget);
    evidence["replacement"] = replacement;
    evidence["kept"] = json!(kept);
    evidence["ledger"] = json!(settled_budget);
}

fn assert_other_and_kept(caller: &Caller, entries: &Entries, evidence: &Value) {
    let second = open(entries, caller, SECOND);
    assert_eq!(read(entries, caller, second, SECOND), evidence["second"]);
    let service = VacancyService::new(&caller.profile);
    let kept = service
        .list(ListInput {
            goal_id: FIRST.into(),
        })
        .unwrap()
        .vacancies;
    assert_eq!(json!(kept), json!([evidence["kept"]]));
    assert!(
        service
            .list(ListInput {
                goal_id: SECOND.into()
            })
            .unwrap()
            .vacancies
            .is_empty()
    );
    assert_eq!(count(caller), 1);
    assert_eq!(json!(ledger_digest(caller)), evidence["ledger"]);
}

#[test]
#[ignore = "started by the native saved-criteria restart test"]
fn visit_goal_in_a_separate_process() {
    let (Ok(stage), Ok(owner)) = (std::env::var(STAGE), std::env::var(OWNER)) else {
        return;
    };
    let root = std::env::current_dir().unwrap();
    let temporary = std::env::temp_dir().canonicalize().unwrap();
    assert_eq!(root.parent(), Some(temporary.as_path()));
    assert!(
        root.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(PREFIX)
    );
    assert_eq!(root.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    Uuid::parse_str(&owner).unwrap();
    assert_eq!(fs::read_to_string(root.join("challenge")).unwrap(), owner);
    let caller = Caller {
        window: "main".into(),
        profile: root.join("profile"),
    };
    // Test-owned receipts live beside, outside the actual application profile.
    let witness = root.join("observations.json");
    let mut evidence: Value = if stage == "save" {
        assert!(!witness.exists());
        save(&caller)
    } else {
        serde_json::from_slice(&fs::read(&witness).unwrap()).unwrap()
    };
    match stage.as_str() {
        "save" => (),
        "reopen_and_confirm" => reopen_and_confirm(&caller, &mut evidence),
        "remove" => {
            let entries = Entries::default();
            let first = open(&entries, &caller, FIRST);
            let saved = read(&entries, &caller, first, FIRST);
            assert_eq!(saved, evidence["replacement"]);
            evidence["removed"] = write(&entries, &caller, first, &saved, Value::Null);
            assert_other_and_kept(&caller, &entries, &evidence);
        }
        "reopen_removed" => {
            let entries = Entries::default();
            let first = open(&entries, &caller, FIRST);
            assert_eq!(read(&entries, &caller, first, FIRST), evidence["removed"]);
            assert_eq!(evidence["removed"]["criteria"], Value::Null);
            assert_other_and_kept(&caller, &entries, &evidence);
        }
        _ => panic!("unknown restart stage"),
    }
    fs::write(witness, serde_json::to_vec(&evidence).unwrap()).unwrap();
    fs::write(root.join("completed"), stage).unwrap();
}
