use super::*;
use crate::goals::CreateGoalInput;

const CHECKED: i64 = 1_800_000_000;
const TITLE: &str = "Synthetic workshop";
const QUERY: &str = "Warehouse coordinator";

fn key(number: u64) -> Uuid {
    Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0000 | u128::from(number))
}

fn create_goal(root: &Path, id: Uuid) {
    GoalStore::new(root)
        .create_goal(CreateGoalInput {
            id: id.to_string(),
            title: TITLE.into(),
            aim: None,
        })
        .unwrap();
}

fn approve(root: &Path, goal: Uuid, campaign: Uuid, prior: i64) {
    let at = CHECKED - 60;
    let review = review(
        root,
        stored(&json!({
            "version":1,"requestId":Uuid::new_v4(),"campaignId":campaign,"expectedRevision":prior,
            "goalId":goal,"connectionId":key(801),"connectionGeneration":key(802),
            "query":QUERY,"allowedDomains":[],"maxCandidates":2,"intervalMinutes":10,
            "maxRuns":3,"expiresAt":CHECKED
        }).to_string()).unwrap(),
        at,
        |_, _| Ok(()),
    ).unwrap();
    let approval = authorize(
        root,
        stored(&json!({
            "version":1,"requestId":Uuid::new_v4(),"campaignId":campaign,"expectedRevision":prior,
            "reviewDigest":review["reviewDigest"]
        }).to_string()).unwrap(),
        at,
        |_, _| Ok(()),
    ).unwrap();
    assert_eq!(approval["revision"], prior + 1);
}

fn fixture_read(root: &Path, label: &str, envelope: Value) -> Value {
    json!(activity::read_fixture(
        root,
        label,
        &envelope,
        CHECKED,
        || {}
    ))
}

fn read_activity(root: &Path, input: Value) -> Value {
    fixture_read(root, "main", json!({"input":input}))
}

fn first(root: &Path) -> Value {
    read_activity(root, json!({"version":1,"action":"first"}))
}

fn select(root: &Path, goal: Uuid, campaign: Uuid, revision: i64) -> Value {
    read_activity(
        root,
        json!({
            "version":1,"action":"select","goalId":goal,"campaignId":campaign,"revision":revision
        }),
    )
}

fn snapshots(root: &Path) -> std::collections::BTreeMap<std::ffi::OsString, Vec<u8>> {
    fs::read_dir(root)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            (entry.file_name(), fs::read(entry.path()).unwrap())
        })
        .collect()
}

#[test]
fn activity_empty_and_boundary_refusal_do_not_initialize_any_store() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let unavailable = json!({"version":1,"status":"unavailable"});
    assert_eq!(
        first(root),
        json!({
            "version":1,"status":"page","checkedAt":CHECKED,"hasPrevious":false,"hasNext":false,"rows":[]
        })
    );
    assert_eq!(
        select(root, key(1), key(2), 1),
        json!({"version":1,"status":"stale"})
    );
    assert_eq!(
        fixture_read(
            root,
            "other",
            json!({"input":{"version":1,"action":"first"}})
        ),
        unavailable
    );
    for input in [
        json!({"version":2,"action":"first"}),
        json!({"version":1,"action":"first","campaignId":key(2)}),
        json!({"version":1,"action":"after","campaignId":null}),
        json!({"version":1,"action":"after","campaignId":Uuid::nil()}),
        json!({"version":1,"action":"after","campaignId":"AAAAAAAA-0000-4000-8000-000000000001"}),
        json!({"version":1,"action":"select","goalId":key(1),"campaignId":key(2),"revision":0}),
        json!({"version":1,"action":"select","goalId":key(1),"campaignId":key(2),"revision":9_007_199_254_740_992_i64}),
        json!([1, "first"]),
        json!({"version":1,"action":"run"}),
    ] {
        assert_eq!(read_activity(root, input), unavailable);
    }
    assert_eq!(
        fixture_read(
            root,
            "main",
            json!({"input":{"version":1,"action":"first"},"path":"/synthetic"})
        ),
        unavailable
    );
    assert!(snapshots(root).is_empty());
    for suffix in ["journal", "wal", "shm"] {
        let leaf = root.join(format!("{FILE}-{suffix}"));
        fs::write(&leaf, b"synthetic orphan").unwrap();
        let before = snapshots(root);
        assert_eq!(first(root), unavailable);
        assert_eq!(snapshots(root), before);
        fs::remove_file(leaf).unwrap();
    }
    fs::write(root.join(FILE), b"malformed synthetic SQLite").unwrap();
    let corrupt = snapshots(root);
    assert_eq!(first(root), unavailable);
    assert_eq!(snapshots(root), corrupt);
}

#[test]
fn activity_pages_both_directions_in_stable_id_order_and_selects_the_exact_plan() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let goal_a = key(101);
    let goal_b = key(102);
    for owner in [goal_a, goal_b] {
        create_goal(root, owner);
    }
    for n in (1..=22).rev() {
        approve(root, if n % 2 == 0 { goal_b } else { goal_a }, key(n), 0);
    }
    let before = snapshots(root);
    let page = first(root);
    assert_eq!(page["hasNext"], true);
    assert_eq!(page["hasPrevious"], false);
    let ids = |page: &Value| {
        page["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["campaignId"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids(&page),
        (1..=20).map(|id| key(id).to_string()).collect::<Vec<_>>()
    );
    assert_eq!(page["rows"][0]["goal"]["title"], TITLE);
    assert_eq!(page["rows"][1]["goal"]["title"], TITLE);
    assert_eq!(page["rows"][0]["goal"]["id"], json!(goal_a));
    assert_eq!(page["rows"][1]["goal"]["id"], json!(goal_b));
    let after = read_activity(
        root,
        json!({"version":1,"action":"after","campaignId":key(20)}),
    );
    assert_eq!(ids(&after), [key(21).to_string(), key(22).to_string()]);
    assert_eq!(after["hasNext"], false);
    assert_eq!(after["hasPrevious"], true);
    assert_eq!(
        read_activity(
            root,
            json!({"version":1,"action":"before","campaignId":key(21)})
        ),
        page
    );
    for (action, anchor) in [("before", key(1)), ("after", key(22)), ("after", key(99))] {
        assert_eq!(
            read_activity(
                root,
                json!({"version":1,"action":action,"campaignId":anchor})
            ),
            json!({"version":1,"status":"stale"})
        );
    }
    assert_eq!(
        select(root, goal_a, key(1), 1),
        json!({
            "version":1,"status":"selection","checkedAt":CHECKED,"row":page["rows"][0]
        })
    );
    assert_eq!(
        select(root, goal_b, key(1), 1),
        json!({"version":1,"status":"stale"})
    );
    assert_eq!(snapshots(root), before);

    approve(root, goal_a, key(1), 1);
    let before_refresh = snapshots(root);
    assert_eq!(
        select(root, goal_a, key(1), 1),
        json!({"version":1,"status":"stale"})
    );
    assert_eq!(select(root, goal_a, key(1), 2)["row"]["revision"], 2);
    assert_eq!(ids(&first(root)), ids(&page));
    assert_eq!(snapshots(root), before_refresh);
}

fn control(root: &Path, goal: Uuid, campaign: Uuid, revision: i64, old: i64, action: &str) {
    worker::change_for_goal(
        root,
        stored(
            &json!({
                "version":1,"requestId":Uuid::new_v4(),"goalId":goal,"campaignId":campaign,
                "expectedRevision":revision,"expectedControlRevision":old,"action":action
            })
            .to_string(),
        )
        .unwrap(),
        CHECKED - 61,
    )
    .unwrap();
}

#[test]
fn activity_preserves_older_controls_and_unresolved_history_without_using_the_latest_attempt_as_authority()
 {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let goal = key(101);
    let campaign = key(1);
    create_goal(root, goal);
    approve(root, goal, campaign, 0);
    control(root, goal, campaign, 1, 0, "enable_background");
    control(root, goal, campaign, 1, 1, "pause");
    approve(root, goal, campaign, 1);
    let defaulted = first(root);
    let row = &defaulted["rows"][0];
    assert_eq!(
        (row["paused"].as_bool(), row["backgroundEnabled"].as_bool()),
        (Some(false), Some(false))
    );
    assert_eq!(row["last"], json!({"kind":"none"}));

    control(root, goal, campaign, 2, 0, "revoke");
    let db = open(root, false).unwrap().unwrap();
    // Deliberately assemble historical and current unresolved rows that the
    // normal revision authorization correctly refuses to create together.
    for n in 0..=8 {
        let (revision, status) = match n {
            0 => (1, "uncertain"),
            1 => (2, "claimed"),
            2 | 3 => (2, "completed"),
            8 => (1, "invalid_response"),
            _ => (1, "completed"),
        };
        db.execute(
            "INSERT INTO attempts VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                key(300 + n).to_string(),
                campaign.to_string(),
                revision,
                CHECKED - 30 + n as i64,
                CHECKED - 10 + (n.min(7) as i64),
                status,
                wire(&Evidence::default()).unwrap()
            ],
        )
        .unwrap();
    }
    db.execute(
        "UPDATE campaigns SET used=3 WHERE id=?1",
        [campaign.to_string()],
    )
    .unwrap();
    drop(db);
    let baseline = snapshots(root);
    let row = &first(root)["rows"][0];
    assert_eq!(
        row["last"],
        json!({"kind":"attempt","revision":1,"startedAt":CHECKED-3,"outcome":"invalid_response"})
    );
    assert_eq!(row["unresolvedCurrent"], true);
    assert_eq!(row["unresolvedEarlier"], true);
    assert_eq!(row["revoked"], true);
    assert_eq!(row["paused"], true);
    assert_eq!(row["expiresAt"], CHECKED);
    assert_eq!(row["used"], row["maxRuns"]);
    assert_eq!(snapshots(root), baseline);
}

#[test]
fn activity_marks_history_overflow_and_refuses_future_unsettled_revisions_or_controls() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let goal = key(101);
    let campaign = key(1);
    create_goal(root, goal);
    approve(root, goal, campaign, 0);
    approve(root, goal, campaign, 1);
    control(root, goal, campaign, 2, 0, "pause");
    let mut db = open(root, false).unwrap().unwrap();
    let tx = db.transaction().unwrap();
    for n in 0..257 {
        tx.execute(
            "INSERT INTO attempts VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                key(1000 + n).to_string(),
                campaign.to_string(),
                if n == 0 { 2 } else { 1 },
                CHECKED - 400 + n as i64,
                CHECKED - 400 + n as i64,
                if n <= 1 { "claimed" } else { "completed" },
                wire(&Evidence::default()).unwrap()
            ],
        )
        .unwrap();
    }
    tx.execute(
        "UPDATE campaigns SET used=1 WHERE id=?1",
        [campaign.to_string()],
    )
    .unwrap();
    tx.commit().unwrap();
    drop(db);
    let before = snapshots(root);
    assert_eq!(
        first(root)["rows"][0]["last"],
        json!({"kind":"unavailable"})
    );
    assert_eq!(first(root)["rows"][0]["unresolvedCurrent"], true);
    assert_eq!(first(root)["rows"][0]["unresolvedEarlier"], true);
    assert_eq!(snapshots(root), before);
    for (table, field, key_id) in [
        ("campaign_controls", "plan_revision", campaign),
        ("attempts", "revision", key(1000)),
    ] {
        let db = open(root, false).unwrap().unwrap();
        let key = if table == "attempts" {
            "id"
        } else {
            "campaign"
        };
        let write = |revision| {
            db.execute(
                &format!("UPDATE {table} SET {field}=?1 WHERE {key}=?2"),
                params![revision, key_id.to_string()],
            )
            .unwrap();
        };
        write(3);
        let invalid = snapshots(root);
        assert_eq!(first(root), json!({"version":1,"status":"unavailable"}));
        assert_eq!(snapshots(root), invalid);
        write(2);
    }
}

#[test]
fn activity_refuses_undebited_current_attempts_but_retains_earlier_attempts() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let goal = key(101);
    let campaign = key(1);
    create_goal(root, goal);
    approve(root, goal, campaign, 0);
    approve(root, goal, campaign, 1);
    let db = open(root, false).unwrap().unwrap();
    let insert = |n, revision, status| {
        db.execute(
            "INSERT INTO attempts VALUES(?1,?2,?3,?4,?4,?5,?6)",
            params![
                key(n).to_string(),
                campaign.to_string(),
                revision,
                CHECKED + n as i64 - 600,
                status,
                wire(&Evidence::default()).unwrap()
            ],
        )
        .unwrap();
    };
    insert(200, 1, "uncertain");
    let row = &first(root)["rows"][0];
    assert_eq!(row["last"]["revision"], 1);
    assert_eq!(row["used"], 0);
    assert_eq!(row["unresolvedEarlier"], true);
    assert_eq!(row["unresolvedCurrent"], false);
    insert(201, 2, "completed");
    let unavailable = json!({"version":1,"status":"unavailable"});
    let unpaid = snapshots(root);
    assert_eq!(first(root), unavailable);
    assert_eq!(select(root, goal, campaign, 2), unavailable);
    assert_eq!(snapshots(root), unpaid);
    db.execute(
        "UPDATE campaigns SET used=1 WHERE id=?1",
        [campaign.to_string()],
    )
    .unwrap();
    assert_eq!(first(root)["rows"][0]["last"]["revision"], 2);
    insert(202, 2, "claimed");
    let over_count = snapshots(root);
    assert_eq!(first(root), unavailable);
    assert_eq!(snapshots(root), over_count);
}

#[test]
fn activity_requires_every_current_debit_to_have_an_attempt() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let goal = key(101);
    let campaign = key(1);
    create_goal(root, goal);
    approve(root, goal, campaign, 0);
    approve(root, goal, campaign, 1);
    let db = open(root, false).unwrap().unwrap();
    let unavailable = json!({"version":1,"status":"unavailable"});
    let set_used = |used| {
        db.execute(
            "UPDATE campaigns SET used=?1 WHERE id=?2",
            params![used, campaign.to_string()],
        )
        .unwrap();
    };
    for older in [false, true] {
        if older {
            db.execute(
                "INSERT INTO attempts VALUES(?1,?2,1,?3,?3,'uncertain',?4)",
                params![
                    key(401).to_string(),
                    campaign.to_string(),
                    CHECKED - 1,
                    wire(&Evidence::default()).unwrap()
                ],
            )
            .unwrap();
        }
        let page = first(root);
        assert_eq!(page["rows"][0]["unresolvedEarlier"], older);
        assert_eq!(select(root, goal, campaign, 2)["row"], page["rows"][0]);
        set_used(1);
        let before = snapshots(root);
        assert_eq!(first(root), unavailable);
        assert_eq!(select(root, goal, campaign, 2), unavailable);
        assert_eq!(snapshots(root), before);
        set_used(0);
    }
}

#[test]
fn activity_withholds_future_attempt_detail_without_hiding_an_unresolved_charge() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let goal = key(101);
    let campaign = key(1);
    create_goal(root, goal);
    approve(root, goal, campaign, 0);
    let db = open(root, false).unwrap().unwrap();
    db.execute(
        "UPDATE campaigns SET used=1 WHERE id=?1",
        [campaign.to_string()],
    )
    .unwrap();
    let attempt = key(401).to_string();
    db.execute(
        "INSERT INTO attempts VALUES(?1,?2,1,?3,?4,'claimed',?5)",
        params![
            attempt,
            campaign.to_string(),
            CHECKED - 1,
            CHECKED,
            wire(&Evidence::default()).unwrap()
        ],
    )
    .unwrap();
    assert_eq!(
        first(root)["rows"][0]["last"],
        json!({"kind":"attempt","revision":1,"startedAt":CHECKED,"outcome":"uncertain"})
    );
    db.execute(
        "UPDATE attempts SET started=?1 WHERE id=?2",
        params![CHECKED + 1, attempt],
    )
    .unwrap();
    let before = snapshots(root);
    let page = first(root);
    assert_eq!(page["checkedAt"], CHECKED);
    assert_eq!(page["rows"][0]["last"], json!({"kind":"unavailable"}));
    assert_eq!(page["rows"][0]["unresolvedCurrent"], true);
    assert_eq!(select(root, goal, campaign, 1)["row"], page["rows"][0]);
    assert_eq!(snapshots(root), before);
}

#[test]
fn activity_goal_date_requires_the_shared_utc_calendar_and_epoch() {
    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let goal = key(101);
    create_goal(root, goal);
    approve(root, goal, key(1), 0);
    let db = Connection::open(root.join("goals.sqlite3")).unwrap();
    for timestamp in ["1970-01-01T00:00:00Z", "9999-12-31T23:59:59.123456789Z"] {
        db.execute("UPDATE goals SET created_at=?1", [timestamp])
            .unwrap();
        assert_eq!(first(root)["rows"][0]["goal"]["createdAt"], timestamp);
    }
    for timestamp in [
        "1969-12-31T23:59:59.999Z",
        "2016-12-31T23:59:60Z",
        "2025-02-29T00:00:00Z",
        "2024-02-29t00:00:00Z",
    ] {
        db.execute("UPDATE goals SET created_at=?1", [timestamp])
            .unwrap();
        let before = snapshots(root);
        assert_eq!(first(root), json!({"version":1,"status":"unavailable"}));
        assert_eq!(snapshots(root), before);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn activity_refuses_byte_equal_replacement_of_either_original_store() {
    use std::{cell::Cell, os::unix::fs::MetadataExt};

    let data = tempfile::tempdir().unwrap();
    let root = data.path();
    let goal = key(101);
    create_goal(root, goal);
    approve(root, goal, key(1), 0);
    let retired = tempfile::tempdir().unwrap();
    let before = snapshots(root);
    for leaf in [FILE, "goals.sqlite3"] {
        let path = root.join(leaf);
        let original = retired.path().join(leaf);
        let inode = fs::metadata(&path).unwrap().ino();
        let call = Cell::new(false);
        let result = activity::read_fixture(
            root,
            "main",
            &json!({"input":{"version":1,"action":"first"}}),
            CHECKED,
            || {
                assert!(!call.replace(true));
                fs::rename(&path, &original).unwrap();
                fs::copy(&original, &path).unwrap();
                assert_ne!(fs::metadata(&path).unwrap().ino(), inode);
            },
        );
        assert!(call.get());
        assert_eq!(json!(result), json!({"version":1,"status":"unavailable"}));
        assert_eq!(snapshots(root), before);
        fs::remove_file(&path).unwrap();
        fs::rename(&original, &path).unwrap();
    }
    fs::remove_file(root.join("goals.sqlite3")).unwrap();
    let unowned = snapshots(root);
    assert_eq!(first(root), json!({"version":1,"status":"unavailable"}));
    assert_eq!(snapshots(root), unowned);
}

#[path = "tests/runs.rs"]
mod runs;
