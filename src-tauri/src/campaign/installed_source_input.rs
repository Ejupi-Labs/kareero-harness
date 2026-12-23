//! Controlled retained source inputs for the independently observed installed journey.

const GOAL: &str = "Synthetic warehouse goal";
const FACTS: [(&str, &str); 2] = [
    ("I checked 12 deliveries on 8 March 2024.", "Warehouse shift note A"),
    ("I recorded 7 stock counts on 9 March 2024.", "Warehouse shift note B"),
];
const MATERIALS: &str = "campaign-reviewed-materials.sqlite3";
const SOURCE_STORES: [&str; 2] = ["campaigns.sqlite3", "goal-vacancies.sqlite3"];

async fn supply(
    _root: &std::path::Path,
    _goal: uuid::Uuid,
) -> Result<serde_json::Value, &'static str> {
    Err("source-input-unimplemented")
}

fn stage_name(_name: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        goal_store::GoalStore,
        goals::CreateGoalInput,
        profile_fact_store::ProfileFactStore,
        profile_facts::{ConfirmationInput, ConfirmationResult},
    };
    use rusqlite::Connection;
    use std::{
        collections::BTreeMap,
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt},
        path::Path,
    };
    use uuid::Uuid;

    // This local unit-test specimen is never used as installed birth evidence.
    // Its catalogue represents an independently expected untouched legacy store.
    fn specimen() -> (tempfile::TempDir, Uuid) {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let goal = Uuid::new_v4();
        GoalStore::new(root)
            .create_goal(CreateGoalInput {
                id: goal.to_string(),
                title: GOAL.into(),
                aim: None,
            })
            .unwrap();
        for (contribution, source) in FACTS {
            assert!(matches!(
                ProfileFactStore::new(root).confirm(ConfirmationInput {
                    request_id: Uuid::new_v4().to_string(),
                    fact_id: None,
                    expected_revision: None,
                    kind: "employment".into(),
                    contribution: contribution.into(),
                    source: source.into(),
                }).unwrap(),
                ConfirmationResult::Committed { .. }
            ));
        }
        let path = root.join(MATERIALS);
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE material_reviews(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,review_digest TEXT NOT NULL,draft_digest TEXT NOT NULL,token TEXT NOT NULL,record TEXT NOT NULL,docx BLOB NOT NULL,content_digest TEXT NOT NULL,save_attempted INTEGER NOT NULL CHECK(save_attempted IN (0,1))) STRICT;")
            .unwrap();
        db.pragma_update(None, "application_id", 0x4b434d54).unwrap();
        db.pragma_update(None, "user_version", 1).unwrap();
        db.close().unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        (directory, goal)
    }

    fn snapshot(root: &Path) -> BTreeMap<String, (u64, u64, Vec<u8>)> {
        fs::read_dir(root)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let meta = entry.metadata().unwrap();
                assert!(meta.is_file());
                (entry.file_name().into_string().unwrap(),
                    (meta.dev(), meta.ino(), fs::read(entry.path()).unwrap()))
            })
            .collect()
    }

    #[test]
    fn source_fixture_only_supplies_existing_goal_eligibility() {
        let (directory, goal) = specimen();
        let root = directory.path();
        let before = snapshot(root);
        let result = tauri::async_runtime::block_on(supply(root, goal)).unwrap();
        assert_eq!(result["schema"], "installed-campaign-source-input-v1");
        assert_eq!(result["goalId"], goal.to_string());
        assert_eq!(result["selection"]["goalId"], goal.to_string());
        assert_eq!(result["observation"]["identity"]["authority"], "greenhouse");
        assert_eq!(result["observation"]["identity"]["tenant"], "synthetic");
        assert_eq!(result["observation"]["identity"]["postingId"], "42");
        assert_eq!(result["observation"]["title"], "Synthetic warehouse role");
        assert_eq!(result["observation"]["sourceUrl"], "https://boards.greenhouse.io/synthetic/jobs/42");
        assert_eq!(result.as_object().unwrap().len(), 7);
        let valid_until = result["validUntil"].as_i64().unwrap();
        assert!(valid_until > super::super::now() && valid_until <= super::super::now() + 600);
        let campaign = Uuid::parse_str(result["campaignId"].as_str().unwrap()).unwrap();
        let assessment = Uuid::parse_str(result["assessmentId"].as_str().unwrap()).unwrap();
        let eligibility = super::super::matching::eligible_for_packet(root, campaign, assessment).unwrap();
        assert_eq!(serde_json::to_value(eligibility.observation_revision).unwrap(), result["observation"]);

        let after = snapshot(root);
        let mut unchanged = after.clone();
        for leaf in SOURCE_STORES {
            assert!(unchanged.remove(leaf).is_some());
        }
        assert_eq!(unchanged, before);
        assert!(tauri::async_runtime::block_on(supply(root, goal)).is_err());
        assert_eq!(snapshot(root), after);
    }

    #[test]
    fn source_fixture_refuses_another_goal_or_incomplete_preserved_baseline() {
        let (directory, goal) = specimen();
        let root = directory.path();
        let before = snapshot(root);
        assert!(tauri::async_runtime::block_on(supply(root, Uuid::new_v4())).is_err());
        assert_eq!(snapshot(root), before);

        ProfileFactStore::new(root).confirm(ConfirmationInput {
            request_id: Uuid::new_v4().to_string(), fact_id: None, expected_revision: None,
            kind: "employment".into(), contribution: "Unrelated synthetic contribution".into(),
            source: "Unrelated synthetic source".into(),
        }).unwrap();
        let before = snapshot(root);
        assert!(tauri::async_runtime::block_on(supply(root, goal)).is_err());
        assert_eq!(snapshot(root), before);
    }

    #[test]
    fn source_fixture_refuses_existing_source_or_unsettled_catalogue() {
        for leaf in SOURCE_STORES.into_iter().chain(["campaigns.sqlite3-journal", "goal-vacancies.sqlite3-wal", "campaign-reviewed-materials.sqlite3-journal"]) {
            let (directory, goal) = specimen();
            let root = directory.path();
            fs::write(root.join(leaf), b"unsettled synthetic file").unwrap();
            let before = snapshot(root);
            assert!(tauri::async_runtime::block_on(supply(root, goal)).is_err());
            assert_eq!(snapshot(root), before);
        }
        let (directory, goal) = specimen();
        let root = directory.path();
        fs::remove_file(root.join(MATERIALS)).unwrap();
        let before = snapshot(root);
        assert!(tauri::async_runtime::block_on(supply(root, goal)).is_err());
        assert_eq!(snapshot(root), before);
    }

    #[test]
    fn installed_source_input_staging_has_a_fixed_name_boundary() {
        assert!(stage_name("kareero-cv.A1b2C3d4E5"));
        for invalid in ["kareero-cv.A1b2C3d4E", "kareero-cv.A1b2C3d4E56", "kareero-cv.A1b2C3d4-5", "kareero-cv.é1b2C3d4E5", "/var/lib/kareero-cv.A1b2C3d4E5", "other.A1b2C3d4E5"] {
            assert!(!stage_name(invalid));
        }
    }
}
