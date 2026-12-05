use super::*;
use crate::{
    goal_agent::store::Store,
    profile_fact_store::ProfileFactStore,
    profile_facts::{ConfirmationInput, ConfirmationResult, ProfileErrorCode, ProfileFact},
};
use rusqlite::Connection;
use std::{path::Path, process::Command};
use uuid::Uuid;

const CHILD: &str = "goal_agent::material_claim::tests::profile_writer_child";
const CASE: &str = "KAREERO_QA_MATERIAL_CLAIM_PROFILE";
const UPDATE: &str = "KAREERO_QA_MATERIAL_FACT_UPDATE";
const PHASE: &str = "KAREERO_QA_MATERIAL_FACT_PHASE";
const POSTING: &str = "synthetic-material-claim";

fn confirmation(base: Option<&ProfileFact>, wording: &str) -> ConfirmationInput {
    ConfirmationInput {
        request_id: Uuid::new_v4().to_string(),
        fact_id: base.map(|fact| fact.id.clone()),
        expected_revision: base.map(|fact| fact.revision.clone()),
        kind: "employment".into(),
        contribution: wording.into(),
        source: "Synthetic inspection notes".into(),
    }
}

fn confirmed(root: &Path) -> ProfileFact {
    let result = ProfileFactStore::new(root)
        .confirm(confirmation(None, "Inspected a delivery."))
        .unwrap();
    let ConfirmationResult::Committed { current_fact, .. } = result else {
        panic!("initial fact was not committed");
    };
    current_fact
}

#[test]
fn stale_material_rolls_back_the_durable_application_claim() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let store = Store::new(root);
    store.write_history(|_| Ok(())).unwrap();
    let fact = confirmed(root);
    let revised = confirmation(Some(&fact), "Counted stock.");
    let changed = ProfileFactStore::new(root).confirm(revised).unwrap();
    assert!(matches!(changed, ConfirmationResult::Committed { .. }));

    let result = store.write_history_with_materials(|tx, guard| {
        tx.execute(
            "INSERT INTO submission_sources(posting_key,url_key,attempt,goal,channel,settled)
             VALUES(?1,NULL,?2,?3,'mail',0)",
            rusqlite::params![
                POSTING,
                Uuid::new_v4().to_string(),
                Uuid::new_v4().to_string()
            ],
        )?;
        *guard = MaterialClaim {
            expected: Some(vec![fact]),
        };
        Ok(())
    });
    assert_eq!(result.unwrap_err().code, "stale_packet");
    let saved = Store::new(root)
        .read_history(|db| {
            Ok(db.query_row(
                "SELECT EXISTS(SELECT 1 FROM submission_sources WHERE posting_key=?1)",
                [POSTING],
                |row| row.get::<_, bool>(0),
            )?)
        })
        .unwrap();
    assert_eq!(saved, Some(false));
}

// A separate native process opens its own SQLite handles and uses the ordinary
// confirmation entrypoint with the same fact revision and request ID on each try.
#[test]
fn profile_writer_child() {
    let Some(directory) = std::env::var_os(CASE) else {
        return;
    };
    let store = ProfileFactStore::new(directory);
    let update: ConfirmationInput = serde_json::from_str(&std::env::var(UPDATE).unwrap()).unwrap();
    let result = store.confirm(update.clone());
    match std::env::var(PHASE).unwrap().as_str() {
        "during" => {
            assert!(matches!(
                result.unwrap_err().code,
                ProfileErrorCode::SaveNotWritten | ProfileErrorCode::SaveOutcomeUnknown
            ));
            assert!(matches!(
                store.check(update).unwrap(),
                ConfirmationResult::NoReceipt {
                    base_matches: true,
                    ..
                }
            ));
        }
        "after" => {
            let ConfirmationResult::Committed { current_fact, .. } = result.unwrap() else {
                panic!("writer did not commit after the admission finished");
            };
            assert_eq!(current_fact.revision, update.request_id);
        }
        _ => panic!("invalid test phase"),
    }
}

fn update_in_child(root: &Path, update: &ConfirmationInput, phase: &str) {
    let input = serde_json::json!({
        "requestId": update.request_id,
        "factId": update.fact_id,
        "expectedRevision": update.expected_revision,
        "kind": update.kind,
        "contribution": update.contribution,
        "source": update.source,
    });
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", CHILD, "--nocapture"])
        .env(CASE, root)
        .env(UPDATE, input.to_string())
        .env(PHASE, phase)
        .output()
        .unwrap();
    assert!(
        child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed;"),
        "writer phase {phase} failed: {}{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn generated_facts_hold_a_competing_process_until_the_admission_commits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let fact = confirmed(root);
    let update = confirmation(Some(&fact), "Checked a later delivery.");
    let admission = root.join("synthetic-claim.sqlite3");
    let mut db = Connection::open(&admission).unwrap();
    db.execute("CREATE TABLE admissions(revision TEXT NOT NULL)", [])
        .unwrap();
    let tx = db.transaction().unwrap();
    tx.execute("INSERT INTO admissions VALUES(?1)", [&fact.revision])
        .unwrap();
    MaterialClaim {
        expected: Some(vec![fact.clone()]),
    }
    .commit(root, || {
        update_in_child(root, &update, "during");
        tx.commit()?;
        Ok(())
    })
    .unwrap();
    drop(db);
    let recorded: String = Connection::open(admission)
        .unwrap()
        .query_row("SELECT revision FROM admissions", [], |row| row.get(0))
        .unwrap();
    assert_eq!(recorded, fact.revision);
    assert_eq!(
        ProfileFactStore::new(root).get(&fact.id).unwrap(),
        Some(fact.clone())
    );
    update_in_child(root, &update, "after");
    assert_eq!(
        ProfileFactStore::new(root)
            .get(&fact.id)
            .unwrap()
            .unwrap()
            .revision,
        update.request_id
    );
}

#[test]
fn an_original_only_claim_commits_with_no_fact_database() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut committed = false;
    MaterialClaim::default()
        .commit(root, || {
            committed = true;
            Ok(())
        })
        .unwrap();
    assert!(committed);
    assert!(!root.join("career-profile.sqlite3").exists());
    // An unexpected directory at the profile path would cause a profile read
    // to fail. Originals must not open it even when it already exists.
    std::fs::create_dir(root.join("career-profile.sqlite3")).unwrap();
    MaterialClaim::default().commit(root, || Ok(())).unwrap();
}
