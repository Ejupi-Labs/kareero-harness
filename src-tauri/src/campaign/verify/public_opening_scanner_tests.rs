use super::{OriginalCampaign, Unavailable};
use crate::{
    campaign::{
        self, Evidence,
        verify::public_openings::{
            self as openings, Search,
            tests::{goal, unverified_public_attempt, verify_public_fixture},
        },
    },
    goal_store::GoalStore,
    goals::Goal,
};
use rusqlite::{Connection, ffi, params};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    ffi::{CStr, c_int, c_uint, c_void},
    fs::{self, File, OpenOptions},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::PathBuf,
};
use uuid::Uuid;

// Observe statement execution inside the real read-only VFS. Keep the SQL authorizer intact.
#[derive(Default, Debug)]
struct Reads {
    phase_one: usize,
    payloads: usize,
}

unsafe extern "C" fn count_reads(
    _: c_uint,
    context: *mut c_void,
    _: *mut c_void,
    sql: *mut c_void,
) -> c_int {
    if !context.is_null() && !sql.is_null() {
        // SQLite borrows both values synchronously until the trace guard unregisters.
        let counts = unsafe { &mut *context.cast::<Reads>() };
        let text = unsafe { CStr::from_ptr(sql.cast()) }.to_bytes();
        if text
            .windows(b"octet_length".len())
            .any(|part| part == b"octet_length")
        {
            counts.phase_one += 1;
        }
        if [
            b"SELECT plan FROM campaigns".as_slice(),
            b"SELECT digest, receipt FROM requests",
            b"SELECT evidence FROM attempts",
        ]
        .iter()
        .any(|prefix| text.starts_with(prefix))
        {
            counts.payloads += 1;
        }
    }
    0
}

struct Trace<'a>(&'a Connection);
impl Drop for Trace<'_> {
    fn drop(&mut self) {
        unsafe {
            ffi::sqlite3_trace_v2(self.0.handle(), 0, None, std::ptr::null_mut());
        }
    }
}

struct Workspace {
    _temporary: tempfile::TempDir,
    profile: PathBuf,
    directory: File,
    original: OriginalCampaign,
    goal: Goal,
    operation: String,
    campaign: String,
    producer: String,
}
impl Workspace {
    fn new() -> Self {
        let temporary = tempfile::tempdir().unwrap();
        let profile = temporary.path().join("app");
        fs::DirBuilder::new().mode(0o700).create(&profile).unwrap();
        let origin = goal(&profile, "Origin");
        let to = goal(&profile, "Destination");
        let input = unverified_public_attempt(&profile, origin, "kareero-fixture", 4201, 1_000);
        let operation = input.operation_id.to_string();
        let campaign_id = input.campaign_id.to_string();
        let producer = campaign::verify::producer_key(input.operation_id, 0);
        let db = campaign::open(&profile, false).unwrap().unwrap();
        // Keep real multibyte text in the source plan before its verified publication.
        db.execute(
            "UPDATE campaigns SET plan=replace(plan,?1,?2) WHERE id=?3",
            params![
                r#""query":"fixture""#,
                r#""query":"ingénierie""#,
                &campaign_id
            ],
        )
        .unwrap();
        drop(db);
        tauri::async_runtime::block_on(verify_public_fixture(
            &profile,
            input,
            1_000,
            false,
            "<h2>Requirements</h2><p>Firmware validation.</p>",
        ))
        .unwrap();
        let goal = GoalStore::new(&profile)
            .get_existing_goal(&to.to_string())
            .unwrap();
        let directory = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(&profile)
            .unwrap();
        let original = OriginalCampaign::open(&profile, &directory).unwrap();
        Self {
            _temporary: temporary,
            profile,
            directory,
            original,
            goal,
            operation,
            campaign: campaign_id,
            producer,
        }
    }

    fn db(&self) -> Connection {
        campaign::open(&self.profile, false).unwrap().unwrap()
    }

    fn fingerprint(&self) -> BTreeMap<String, (u64, u64, Vec<u8>)> {
        fs::read_dir(&self.profile)
            .unwrap()
            .map(|entry| {
                let path = entry.unwrap().path();
                let m = path.symlink_metadata().unwrap();
                (
                    path.file_name().unwrap().to_string_lossy().into_owned(),
                    (
                        m.dev(),
                        m.ino(),
                        Sha256::digest(fs::read(path).unwrap()).to_vec(),
                    ),
                )
            })
            .collect()
    }

    fn scan(&self, current: bool) -> (Result<Value, Unavailable>, Reads) {
        let before = self.fingerprint();
        let mut counts = Reads::default();
        let page = self.original.with_snapshot(
            &self.profile,
            &self.directory,
            || current.then_some(()).ok_or(Unavailable),
            |snapshot| {
                let (db, witness) = snapshot.ok_or(Unavailable)?;
                let rc = unsafe {
                    ffi::sqlite3_trace_v2(
                        db.handle(),
                        ffi::SQLITE_TRACE_STMT as c_uint,
                        Some(count_reads),
                        std::ptr::from_mut(&mut counts).cast(),
                    )
                };
                assert_eq!(rc, ffi::SQLITE_OK);
                let _guard = Trace(db);
                let projection =
                    openings::project_snapshot(db, witness, self.goal.clone(), 2_000, None, None)
                        .map_err(|_| Unavailable)?;
                let page = openings::page_from_snapshot(
                    Some(projection),
                    Search {
                        terms: "strasse".into(),
                        continuation: None,
                    },
                    None,
                )
                .map_err(|_| Unavailable)?;
                serde_json::to_value(page).map_err(|_| Unavailable)
            },
        );
        assert_eq!(self.fingerprint(), before);
        (page, counts)
    }

    fn expect_bytes(&self, label: &str, bytes: i64, eligible: bool) {
        let (page, counts) = self.scan(true);
        assert!(counts.phase_one > 0, "{label}");
        if eligible {
            let result = page.unwrap();
            let rows = result["openings"].as_array().unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0]["identity"]["postingId"], "4201");
            assert!(rows[0]["originGoalLabel"].is_null());
            assert!(counts.payloads >= 3, "{label}: {counts:?}");
        } else {
            assert!(page.is_err(), "{label}");
            assert_eq!(counts.payloads, 0, "{label}: {counts:?}");
        }
        eprintln!(
            "scanner field={label} bytes={bytes} eligible={eligible} metadata={} payloads={}",
            counts.phase_one, counts.payloads
        );
    }
}

fn padded(original: &str, bytes: i64) -> String {
    let extra = usize::try_from(bytes)
        .unwrap()
        .checked_sub(original.len())
        .unwrap();
    let mut value = original.to_string();
    value.extend(std::iter::repeat_n(' ', extra));
    value
}

#[test]
fn original_campaign_scan_checks_plan_producer_and_attempt_byte_limits_before_loading_any_payload()
{
    let ws = Workspace::new();
    let db = ws.db();
    let cases = [
        (
            "plan",
            "SELECT plan FROM campaigns WHERE id=?1",
            "UPDATE campaigns SET plan=?2 WHERE id=?1",
            &ws.campaign,
            openings::MAX_PLAN_BYTES,
        ),
        (
            "producer",
            "SELECT receipt FROM requests WHERE id=?1",
            "UPDATE requests SET receipt=?2 WHERE id=?1",
            &ws.producer,
            openings::MAX_PRODUCER_BYTES,
        ),
        (
            "attempt",
            "SELECT evidence FROM attempts WHERE id=?1",
            "UPDATE attempts SET evidence=?2 WHERE id=?1",
            &ws.operation,
            openings::MAX_CAMPAIGN_EVIDENCE_BYTES,
        ),
    ];
    for (field, select, update, key, limit) in cases {
        let original: String = db.query_row(select, [key], |r| r.get(0)).unwrap();
        if field == "plan" {
            assert!(original.contains("ingénierie"));
        }
        for bytes in [limit - 1, limit, limit + 1] {
            let value = padded(&original, bytes);
            if field == "plan" && bytes == limit + 1 {
                assert!(value.chars().count() <= limit as usize);
            }
            db.execute(update, params![key, value]).unwrap();
            ws.expect_bytes(field, bytes, bytes <= limit);
        }
        db.execute(update, params![key, original]).unwrap();
    }
}

#[test]
fn original_campaign_scan_checks_the_aggregate_byte_limit_even_when_each_attempt_fits() {
    let ws = Workspace::new();
    let db = ws.db();
    let cap = openings::MAX_CAMPAIGN_EVIDENCE_BYTES;
    let others: i64 = db.query_row(
        "SELECT octet_length(plan)+octet_length(digest)+octet_length(receipt) FROM campaigns,requests
         WHERE campaigns.id=?1 AND requests.id=?2", params![ws.campaign,ws.producer], |r| r.get(0)).unwrap();
    let first: String = db
        .query_row(
            "SELECT evidence FROM attempts WHERE id=?1",
            [&ws.operation],
            |r| r.get(0),
        )
        .unwrap();
    db.execute(
        "UPDATE attempts SET evidence=?1 WHERE id=?2",
        params![padded(&first, cap), ws.operation],
    )
    .unwrap();
    let empty = campaign::wire(&Evidence::default()).unwrap();
    let third = Uuid::new_v4().to_string();
    let insert = "INSERT INTO attempts VALUES(?1,?2,1,?3,10,'completed',?4)";
    db.execute(
        insert,
        params![
            Uuid::new_v4().to_string(),
            &ws.campaign,
            11,
            padded(&empty, cap)
        ],
    )
    .unwrap();
    db.execute(insert, params![&third, &ws.campaign, 12, &empty])
        .unwrap();
    for bytes in [
        openings::MAX_SCAN_BYTES - 1,
        openings::MAX_SCAN_BYTES,
        openings::MAX_SCAN_BYTES + 1,
    ] {
        let last = bytes - 2 * cap - others;
        assert!(last > 0 && last <= cap);
        db.execute(
            "UPDATE attempts SET evidence=?1 WHERE id=?2",
            params![padded(&empty, last), &third],
        )
        .unwrap();
        ws.expect_bytes("aggregate", bytes, bytes <= openings::MAX_SCAN_BYTES);
    }
}

#[test]
fn returning_a_computed_public_opening_requires_the_original_campaign_file_and_current_reader() {
    let ws = Workspace::new();
    let (first, _) = ws.scan(true);
    let first = first.unwrap();
    let (same, _) = ws.scan(true);
    assert_eq!(first, same.unwrap());
    assert_eq!(first["openings"][0]["identity"]["postingId"], "4201");
    let (withdrawn, reads) = ws.scan(false);
    assert!(withdrawn.is_err());
    assert_eq!(reads.phase_one + reads.payloads, 0);

    let named = ws.profile.join(campaign::FILE);
    let replacement = ws.profile.join("equal-copy");
    fs::copy(&named, &replacement).unwrap();
    let current = named.metadata().unwrap();
    let new = replacement.metadata().unwrap();
    assert_ne!((current.dev(), current.ino()), (new.dev(), new.ino()));
    assert_eq!(fs::read(&named).unwrap(), fs::read(&replacement).unwrap());
    fs::rename(&replacement, &named).unwrap();
    let (replaced, reads) = ws.scan(true);
    assert!(replaced.is_err());
    assert_eq!(reads.phase_one + reads.payloads, 0);
}

#[test]
fn a_completed_public_scan_rejects_restoration_of_the_campaign_before_release() {
    let ws = Workspace::new();
    let (page, _) = ws.scan(true);
    assert!(page.is_ok());
    let named = ws.profile.join(campaign::FILE);
    let displaced = ws.profile.join("held-original-campaign");
    fs::rename(&named, &displaced).unwrap();
    fs::rename(&displaced, &named).unwrap();
    let (page, reads) = ws.scan(true);
    assert!(page.is_err());
    assert_eq!(reads.phase_one + reads.payloads, 0);
}
