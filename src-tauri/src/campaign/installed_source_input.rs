//! Controlled retained source inputs for the independently observed installed journey.

use super::{Plan, draft_order_fixture, matching, now, stored, validate_campaign_store};
use crate::{
    campaign_document_packet::Scope,
    career_document_db::{check_read_snapshot, open_initialized_read},
    goal_store::GoalStore,
    profile_fact_store::ProfileFactStore,
};
use serde_json::{Value, json};
use std::{
    ffi::CStr,
    fs::{self, Metadata, OpenOptions},
    io::{ErrorKind, Read},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
};
use uuid::Uuid;

const GOAL: &str = "Synthetic warehouse goal";
const FACTS: [(&str, &str); 2] = [
    (
        "I checked 12 deliveries on 8 March 2024.",
        "Warehouse shift note A",
    ),
    (
        "I recorded 7 stock counts on 9 March 2024.",
        "Warehouse shift note B",
    ),
];
const MATERIALS: &str = "campaign-reviewed-materials.sqlite3";
const SOURCE_STORES: [&str; 2] = ["campaigns.sqlite3", "goal-vacancies.sqlite3"];
const MATERIAL_SCHEMA: &str = "CREATE TABLE material_reviews(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,review_digest TEXT NOT NULL,draft_digest TEXT NOT NULL,token TEXT NOT NULL,record TEXT NOT NULL,docx BLOB NOT NULL,content_digest TEXT NOT NULL,save_attempted INTEGER NOT NULL CHECK(save_attempted IN (0,1))) STRICT";
const ADMISSION: &str = "source-input-admission";
const BASELINE: &str = "source-input-baseline";
const EVIDENCE: &str = "source-input-evidence";

fn require(condition: bool, reason: &'static str) -> Result<(), &'static str> {
    condition.then_some(()).ok_or(reason)
}

fn absent(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(error) if error.kind() == ErrorKind::NotFound)
}

fn empty_materials(root: &Path) -> Result<(), &'static str> {
    let (db, witness) = open_initialized_read(root, MATERIALS).map_err(|_| BASELINE)?;
    let header: (i64, i64, i64) = db.query_row(
        "SELECT application_id,user_version,(SELECT count(*) FROM sqlite_schema WHERE sql IS NOT NULL) FROM pragma_application_id,pragma_user_version",
        [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).map_err(|_| BASELINE)?;
    require(header == (0x4b434d54, 1, 1), BASELINE)?;
    let schema: String = db
        .query_row(
            "SELECT sql FROM sqlite_schema WHERE type='table' AND name='material_reviews'",
            [],
            |row| row.get(0),
        )
        .map_err(|_| BASELINE)?;
    let count: i64 = db
        .query_row("SELECT count(*) FROM material_reviews", [], |row| {
            row.get(0)
        })
        .map_err(|_| BASELINE)?;
    require(schema == MATERIAL_SCHEMA && count == 0, BASELINE)?;
    check_read_snapshot(&witness, root, MATERIALS).map_err(|_| BASELINE)?;
    db.close().map_err(|_| BASELINE)?;
    check_read_snapshot(&witness, root, MATERIALS).map_err(|_| BASELINE)
}

fn retained_goal_and_facts(root: &Path, goal: Uuid) -> Result<(), &'static str> {
    require(
        goal.get_version_num() == 4 && goal.get_variant() == uuid::Variant::RFC4122,
        BASELINE,
    )?;
    let goals = GoalStore::new(root);
    let saved = goals.list_saved_goals(None).map_err(|_| BASELINE)?;
    let [row] = saved.goals.as_slice() else {
        return Err(BASELINE);
    };
    require(
        saved.next_goal_id.is_none() && row.id == goal.to_string() && row.title == GOAL,
        BASELINE,
    )?;
    let original = goals.get_existing_goal(&row.id).map_err(|_| BASELINE)?;
    require(original.title == GOAL && original.aim.is_none(), BASELINE)?;
    ProfileFactStore::new(root).with_existing_facts(
        |facts| {
            let [first, second] = facts else {
                return Err(BASELINE);
            };
            require(
                first.id != second.id && first.revision != second.revision,
                BASELINE,
            )?;
            require(
                FACTS.iter().all(|(contribution, source)| {
                    facts
                        .iter()
                        .filter(|fact| {
                            fact.kind == "employment"
                                && fact.contribution == *contribution
                                && fact.source == *source
                        })
                        .count()
                        == 1
                }),
                BASELINE,
            )
        },
        |_| BASELINE,
    )
}

fn source_inputs_absent(root: &Path) -> Result<(), &'static str> {
    for leaf in SOURCE_STORES {
        require(absent(&root.join(leaf)), BASELINE)?;
        for suffix in ["-journal", "-wal", "-shm"] {
            require(absent(&root.join(format!("{leaf}{suffix}"))), BASELINE)?;
        }
    }
    require(
        absent(&root.join(crate::career_documents::FILE))
            && absent(&root.join("saved-cv-inspection")),
        BASELINE,
    )
}

async fn supply(root: &Path, goal: Uuid) -> Result<Value, &'static str> {
    require(
        root.is_absolute() && fs::canonicalize(root).map_err(|_| BASELINE)? == root,
        BASELINE,
    )?;
    source_inputs_absent(root)?;
    retained_goal_and_facts(root, goal)?;
    empty_materials(root)?;
    let adoption = draft_order_fixture::current_campaign(root, goal, "42").await;
    let Scope::Campaign(campaign) = adoption.scope else {
        return Err(EVIDENCE);
    };
    require(adoption.selection.goal_id == goal.to_string(), EVIDENCE)?;
    let eligibility =
        matching::eligible_for_packet(root, campaign, adoption.assessment).map_err(|_| EVIDENCE)?;
    let observed = eligibility.observation_revision;
    require(
        eligibility.goal_id == goal
            && eligibility.assessment_id == adoption.assessment
            && eligibility.vacancy_source_identity == observed.identity
            && observed.identity.authority == "greenhouse"
            && observed.identity.tenant == "synthetic"
            && observed.identity.posting_id == "42"
            && observed.title == "Synthetic warehouse role"
            && observed.source_url == "https://boards.greenhouse.io/synthetic/jobs/42",
        EVIDENCE,
    )?;

    let (db, witness) = open_initialized_read(root, SOURCE_STORES[0]).map_err(|_| EVIDENCE)?;
    validate_campaign_store(&db).map_err(|_| EVIDENCE)?;
    let (revision, used, plan): (i64, i64, String) = db
        .query_row(
            "SELECT revision,used,plan FROM campaigns WHERE id=?1",
            [campaign.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|_| EVIDENCE)?;
    let plan: Plan = stored(&plan).map_err(|_| EVIDENCE)?;
    let counts: (i64, i64, i64) = db.query_row(
        "SELECT (SELECT count(*) FROM campaigns),(SELECT count(*) FROM attempts),(SELECT count(*) FROM attempts WHERE campaign=?1 AND revision=?2 AND status='completed')",
        rusqlite::params![campaign.to_string(), revision], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).map_err(|_| EVIDENCE)?;
    require(
        counts == (1, 1, 1)
            && revision == 1
            && used == 1
            && plan.max_runs == 1
            && plan.goal_id == goal
            && plan.expires_at > now()
            && plan.expires_at <= now() + 600,
        EVIDENCE,
    )?;
    check_read_snapshot(&witness, root, SOURCE_STORES[0]).map_err(|_| EVIDENCE)?;
    db.close().map_err(|_| EVIDENCE)?;
    check_read_snapshot(&witness, root, SOURCE_STORES[0]).map_err(|_| EVIDENCE)?;
    retained_goal_and_facts(root, goal)?;
    empty_materials(root)?;
    Ok(
        json!({"schema":"installed-campaign-source-input-v1", "goalId":goal,
        "campaignId":campaign, "assessmentId":adoption.assessment, "selection":adoption.selection,
        "observation":observed, "validUntil":plan.expires_at}),
    )
}

fn stage_name(name: &str) -> bool {
    name.strip_prefix("kareero-cv.").is_some_and(|suffix| {
        suffix.len() == 10 && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

fn check_account(uid: u32, gid: u32, home: &Path) -> Result<(), &'static str> {
    let mut entry = std::mem::MaybeUninit::<libc::passwd>::uninit();
    let mut result = std::ptr::null_mut();
    let mut buffer = vec![0u8; 65536];
    let status = unsafe {
        libc::getpwuid_r(
            uid,
            entry.as_mut_ptr(),
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            &mut result,
        )
    };
    require(status == 0 && result == entry.as_mut_ptr(), ADMISSION)?;
    let entry = unsafe { entry.assume_init() };
    require(
        entry.pw_uid == uid
            && entry.pw_gid == gid
            && !entry.pw_name.is_null()
            && !entry.pw_shell.is_null()
            && !entry.pw_dir.is_null(),
        ADMISSION,
    )?;
    require(
        unsafe {
            CStr::from_ptr(entry.pw_name).to_bytes() == b"kareero-cv-check"
                && CStr::from_ptr(entry.pw_shell).to_bytes() == b"/usr/sbin/nologin"
                && CStr::from_ptr(entry.pw_dir).to_bytes() == home.as_os_str().as_bytes()
        },
        ADMISSION,
    )
}

fn staged_file(meta: &Metadata, gid: u32, mode: u32) -> bool {
    meta.is_file()
        && meta.uid() == 0
        && meta.gid() == gid
        && meta.nlink() == 1
        && meta.mode() & 0o7777 == mode
}

fn admitted_workspace() -> Result<PathBuf, &'static str> {
    let uid = unsafe { libc::geteuid() };
    let gid = unsafe { libc::getegid() };
    require(
        uid != 0
            && uid == unsafe { libc::getuid() }
            && gid != 0
            && gid == unsafe { libc::getgid() },
        ADMISSION,
    )?;
    let home = PathBuf::from(std::env::var_os("HOME").ok_or(ADMISSION)?);
    let stage = home.parent().ok_or(ADMISSION)?;
    let name = stage
        .file_name()
        .and_then(|part| part.to_str())
        .ok_or(ADMISSION)?;
    require(
        home.file_name().is_some_and(|part| part == "home")
            && stage.parent() == Some(Path::new("/var/lib"))
            && stage_name(name)
            && fs::canonicalize(&home).map_err(|_| ADMISSION)? == home
            && std::env::current_dir().map_err(|_| ADMISSION)? == home,
        ADMISSION,
    )?;
    check_account(uid, gid, &home)?;
    for ancestor in stage.ancestors() {
        let meta = fs::symlink_metadata(ancestor).map_err(|_| ADMISSION)?;
        require(
            meta.is_dir() && meta.uid() == 0 && meta.mode() & 0o022 == 0,
            ADMISSION,
        )?;
        if ancestor == stage {
            require(
                meta.gid() == gid && meta.mode() & 0o7777 == 0o750,
                ADMISSION,
            )?;
        }
    }
    let private = fs::symlink_metadata(&home).map_err(|_| ADMISSION)?;
    require(
        private.is_dir()
            && private.uid() == uid
            && private.gid() == gid
            && private.mode() & 0o7777 == 0o700,
        ADMISSION,
    )?;
    for (variable, relative) in [
        ("XDG_CONFIG_HOME", "config"),
        ("XDG_DATA_HOME", ".local/share"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_STATE_HOME", "state"),
        ("XDG_RUNTIME_DIR", "runtime"),
    ] {
        let expected = home.join(relative);
        require(
            std::env::var_os(variable).as_deref() == Some(expected.as_os_str())
                && fs::canonicalize(&expected).map_err(|_| ADMISSION)? == expected,
            ADMISSION,
        )?;
    }
    let executable = stage.join("source-input-native");
    require(
        std::env::current_exe().map_err(|_| ADMISSION)? == executable
            && staged_file(
                &fs::symlink_metadata(&executable).map_err(|_| ADMISSION)?,
                gid,
                0o550,
            ),
        ADMISSION,
    )?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(stage.join("source-input-account"))
        .map_err(|_| ADMISSION)?;
    require(
        staged_file(&file.metadata().map_err(|_| ADMISSION)?, gid, 0o440),
        ADMISSION,
    )?;
    let mut bytes = Vec::new();
    file.take(32)
        .read_to_end(&mut bytes)
        .map_err(|_| ADMISSION)?;
    require(bytes == format!("{uid}\n").as_bytes(), ADMISSION)?;
    let suffix = name.strip_prefix("kareero-cv.").ok_or(ADMISSION)?;
    require(
        fs::read_to_string("/proc/self/cgroup").map_err(|_| ADMISSION)?
            == format!("0::/system.slice/kareero-cv-{suffix}.service\n"),
        ADMISSION,
    )?;
    let interfaces = fs::read_to_string("/proc/net/dev").map_err(|_| ADMISSION)?;
    let names = interfaces
        .lines()
        .skip(2)
        .map(|row| row.split_once(':').map(|(name, _)| name.trim()))
        .collect::<Vec<_>>();
    require(names == [Some("lo")], ADMISSION)?;
    let root = home.join(".local/share/com.ejupilabs.kareero");
    require(
        dirs::data_local_dir().as_deref() == root.parent()
            && fs::canonicalize(&root).map_err(|_| ADMISSION)? == root,
        ADMISSION,
    )?;
    let meta = fs::symlink_metadata(&root).map_err(|_| ADMISSION)?;
    require(
        meta.is_dir() && meta.uid() == uid && meta.gid() == gid && meta.mode() & 0o7777 == 0o700,
        ADMISSION,
    )?;
    Ok(root)
}

#[test]
#[ignore = "requires the independently admitted installed source preparation account"]
fn supply_installed_campaign_source() {
    let root = admitted_workspace().expect("source input admission");
    let goal_text = std::env::var("KAREERO_INSTALLED_SOURCE_GOAL").expect("source input goal");
    let goal = Uuid::parse_str(&goal_text).expect("source input goal");
    assert_eq!(goal.to_string(), goal_text);
    let receipt =
        tauri::async_runtime::block_on(supply(&root, goal)).expect("source input outcome");
    assert_eq!(admitted_workspace(), Ok(root));
    println!("\n{receipt}");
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
                ProfileFactStore::new(root)
                    .confirm(ConfirmationInput {
                        request_id: Uuid::new_v4().to_string(),
                        fact_id: None,
                        expected_revision: None,
                        kind: "employment".into(),
                        contribution: contribution.into(),
                        source: source.into(),
                    })
                    .unwrap(),
                ConfirmationResult::Committed { .. }
            ));
        }
        let path = root.join(MATERIALS);
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE material_reviews(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,review_digest TEXT NOT NULL,draft_digest TEXT NOT NULL,token TEXT NOT NULL,record TEXT NOT NULL,docx BLOB NOT NULL,content_digest TEXT NOT NULL,save_attempted INTEGER NOT NULL CHECK(save_attempted IN (0,1))) STRICT;")
            .unwrap();
        db.pragma_update(None, "application_id", 0x4b434d54)
            .unwrap();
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
                (
                    entry.file_name().into_string().unwrap(),
                    (meta.dev(), meta.ino(), fs::read(entry.path()).unwrap()),
                )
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
        assert_eq!(
            result["observation"]["sourceUrl"],
            "https://boards.greenhouse.io/synthetic/jobs/42"
        );
        assert_eq!(result.as_object().unwrap().len(), 7);
        let valid_until = result["validUntil"].as_i64().unwrap();
        assert!(valid_until > super::super::now() && valid_until <= super::super::now() + 600);
        let campaign = Uuid::parse_str(result["campaignId"].as_str().unwrap()).unwrap();
        let assessment = Uuid::parse_str(result["assessmentId"].as_str().unwrap()).unwrap();
        let eligibility =
            super::super::matching::eligible_for_packet(root, campaign, assessment).unwrap();
        assert_eq!(
            serde_json::to_value(eligibility.observation_revision).unwrap(),
            result["observation"]
        );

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

        ProfileFactStore::new(root)
            .confirm(ConfirmationInput {
                request_id: Uuid::new_v4().to_string(),
                fact_id: None,
                expected_revision: None,
                kind: "employment".into(),
                contribution: "Unrelated synthetic contribution".into(),
                source: "Unrelated synthetic source".into(),
            })
            .unwrap();
        let before = snapshot(root);
        assert!(tauri::async_runtime::block_on(supply(root, goal)).is_err());
        assert_eq!(snapshot(root), before);
    }

    #[test]
    fn source_fixture_refuses_existing_source_or_unsettled_catalogue() {
        for leaf in SOURCE_STORES.into_iter().chain([
            "campaigns.sqlite3-journal",
            "goal-vacancies.sqlite3-wal",
            "campaign-reviewed-materials.sqlite3-journal",
        ]) {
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
        for invalid in [
            "kareero-cv.A1b2C3d4E",
            "kareero-cv.A1b2C3d4E56",
            "kareero-cv.A1b2C3d4-5",
            "kareero-cv.é1b2C3d4E5",
            "/var/lib/kareero-cv.A1b2C3d4E5",
            "other.A1b2C3d4E5",
        ] {
            assert!(!stage_name(invalid));
        }
    }
}
