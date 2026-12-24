//! Reopen the exact personal receipt in a process with no live review or source.
use super::{
    ApplicantPurpose, Caller, CampaignError, Entries, FirstApplicantAuthority, SavedGoalFeature,
    Uuid, Value, assess_request, check_request, json, local_letter_test_owner, personal_request,
};
use crate::applicant_enrollment_bootstrap::linux::anchor::OriginalContinuity;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write, stdin},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

const MAX_HANDOFF_BYTES: usize = 8 * 1024;
const MAX_OUTPUT_BYTES: usize = 8 * 1024;
const READ_COMPLETE: &str = "PROTECTED_ASSESSMENT_COLD_REPLAY_CONFIRMED";
const CAMPAIGN_FILE: &str = "campaigns.sqlite3";
const POLICY_FILE: &str = "applicant-enrollment/employer-exclusions.owner";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Handoff {
    goal: Uuid,
    other_goal: Uuid,
    original: Value,
    receipt: [u8; 32],
    history: [u8; 32],
}

fn digest(value: &Value) -> [u8; 32] {
    let bytes = serde_json::to_vec(value).expect("encode the typed cold observation");
    Sha256::digest(bytes).into()
}

fn history_request() -> Value {
    json!({"action":"history","continuation":null})
}

fn selector() -> String {
    let (_, module) = module_path!().split_once("::").expect("cold replay module");
    format!("{module}::reopen_the_exact_protected_assessment_without_live_employer_owners")
}

fn completed(output: &Output, selector: &str, marker: &str) -> bool {
    if !output.status.success()
        || !output.stderr.is_empty()
        || output.stdout.len() > MAX_OUTPUT_BYTES
    {
        return false;
    }
    let Ok(text) = std::str::from_utf8(&output.stdout) else {
        return false;
    };
    let lines = text
        .lines()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>();
    let [
        "running 1 test",
        test,
        "successes:",
        header,
        reported,
        "successes:",
        role,
        result,
    ] = lines.as_slice()
    else {
        return false;
    };
    let Some((filtered, duration)) = result
        .strip_prefix("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; ")
        .and_then(|summary| summary.split_once(" filtered out; finished in "))
    else {
        return false;
    };
    let Some((seconds, fraction)) = duration
        .strip_suffix('s')
        .and_then(|time| time.split_once('.'))
    else {
        return false;
    };
    let decimal = |word: &str| !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit());
    text.ends_with('\n')
        && *reported == marker
        && *test == format!("test {selector} ... ok")
        && *header == format!("---- {selector} stdout ----")
        && *role == format!("    {selector}")
        && decimal(filtered)
        && decimal(seconds)
        && decimal(fraction)
}

struct HeldAside {
    original: PathBuf,
    displaced: PathBuf,
}

impl HeldAside {
    fn new(original: PathBuf) -> Self {
        let displaced = original.with_extension("cold-assessment-held");
        assert!(fs::symlink_metadata(&original).is_ok_and(|metadata| metadata.is_file()));
        assert!(absent(&displaced));
        fs::rename(&original, &displaced).expect("hold one synthetic original for the cold child");
        Self {
            original,
            displaced,
        }
    }

    fn restore(&self) -> bool {
        absent(&self.original) && fs::rename(&self.displaced, &self.original).is_ok()
    }
}

impl Drop for HeldAside {
    fn drop(&mut self) {
        if !absent(&self.displaced) {
            // Only restore into the empty original name. Preserve any
            // unexpected replacement for the disposable case's cleanup.
            let _ = self.restore();
        }
    }
}

fn absent(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

#[derive(Eq, PartialEq)]
struct OriginalObject {
    path: PathBuf,
    identity: (u64, u64, u32, u32, u32),
    extent: (u64, u64),
    changes: (i64, i64, i64, i64),
    content: Option<[u8; 32]>,
}

fn observe(path: &Path, watch: &OriginalContinuity, objects: &mut Vec<OriginalObject>) {
    let named = fs::symlink_metadata(path).expect("inspect the original fixture object");
    assert!(named.is_file() || named.is_dir());
    let flags =
        libc::O_NOFOLLOW | libc::O_NONBLOCK | if named.is_dir() { libc::O_DIRECTORY } else { 0 };
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(path)
        .expect("open the exact fixture object for observation");
    let held = file.metadata().expect("inspect the held fixture object");
    assert!(held.dev() == named.dev() && held.ino() == named.ino());
    let content = if held.is_file() {
        watch
            .observe_database(&file)
            .expect("watch the original content");
        let mut digest = Sha256::new();
        let mut buffer = [0; 8192];
        loop {
            let count = file
                .read(&mut buffer)
                .expect("read the original fixture content");
            if count == 0 {
                break;
            }
            digest.update(&buffer[..count]);
        }
        Some(digest.finalize().into())
    } else {
        watch
            .observe(&file, false)
            .expect("watch the original directory");
        let mut children = fs::read_dir(path)
            .expect("list the original fixture directory")
            .map(|child| child.expect("read one fixture entry").path())
            .collect::<Vec<_>>();
        children.sort_unstable();
        for child in children {
            observe(&child, watch, objects);
        }
        None
    };
    objects.push(OriginalObject {
        path: path.to_owned(),
        identity: (held.dev(), held.ino(), held.mode(), held.uid(), held.gid()),
        extent: (held.len(), held.nlink()),
        changes: (
            held.mtime(),
            held.mtime_nsec(),
            held.ctime(),
            held.ctime_nsec(),
        ),
        content,
    });
}

fn snapshot(
    fixture: &local_letter_test_owner::Fixture,
) -> (OriginalContinuity, Vec<OriginalObject>) {
    let watch = OriginalContinuity::new().expect("observe a disposable account");
    let mut objects = Vec::new();
    observe(&fixture.root, &watch, &mut objects);
    observe(&fixture.config, &watch, &mut objects);
    assert!(watch.current(), "the originals changed during observation");
    (watch, objects)
}

pub(super) fn observe_reader(
    fixture: &local_letter_test_owner::Fixture,
    selector: &str,
    marker: &str,
    message: Vec<u8>,
) -> bool {
    assert!(!message.is_empty() && message.len() <= MAX_HANDOFF_BYTES);
    let (observed, originals) = snapshot(fixture);
    let mut reader = Command::new(std::env::current_exe().expect("current native test binary"))
        .args([
            "--exact",
            selector,
            "--ignored",
            "--show-output",
            "--test-threads=1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("launch the exact cold reader");
    let sent = reader
        .stdin
        .take()
        .expect("private child pipe")
        .write_all(&message)
        .is_ok();
    drop(message);
    let output = reader.wait_with_output().expect("reap the cold reader");
    let (_, after) = snapshot(fixture);
    let unmodified = observed.current() && originals == after;

    sent && completed(&output, selector, marker) && unmodified
}

pub(super) fn prove(
    fixture: &local_letter_test_owner::Fixture,
    [goal, other_goal]: [Uuid; 2],
    original: &Value,
    receipt: &Value,
    history: &Value,
) -> bool {
    let handoff = Handoff {
        goal,
        other_goal,
        original: original.clone(),
        receipt: digest(receipt),
        history: digest(history),
    };
    let message = serde_json::to_vec(&handoff).expect("encode only the private cold handoff");
    assert!(!message.is_empty() && message.len() <= MAX_HANDOFF_BYTES);
    let campaign = HeldAside::new(fixture.root.join(CAMPAIGN_FILE));
    let policy = HeldAside::new(fixture.config.join(POLICY_FILE));
    let confirmed = observe_reader(fixture, &selector(), READ_COMPLETE, message);
    // Both names remain withheld until the child has exited and its whole
    // read has been accounted for. The parent then returns each original.
    let source_restored = campaign.restore();
    let policy_restored = policy.restore();
    confirmed && source_restored && policy_restored
}

#[test]
#[ignore = "launched from the protected employer discovery fixture using a private handoff"]
fn reopen_the_exact_protected_assessment_without_live_employer_owners() {
    let (profile, config) = local_letter_test_owner::isolated_location()
        .expect("cold replay requires a marked disposable account");
    assert!(absent(&profile.join(CAMPAIGN_FILE)) && absent(&config.join(POLICY_FILE)));

    let mut bytes = Vec::new();
    stdin()
        .lock()
        .take(MAX_HANDOFF_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .expect("read the private cold handoff");
    assert!(!bytes.is_empty() && bytes.len() <= MAX_HANDOFF_BYTES);
    let Handoff {
        goal,
        other_goal,
        original,
        receipt,
        history,
    } = serde_json::from_slice(&bytes).unwrap_or_else(|_| panic!("the cold handoff was invalid"));
    assert!(!goal.is_nil() && !other_goal.is_nil() && goal != other_goal);

    let issuer = FirstApplicantAuthority::new(config);
    let entries = Entries::default();
    let caller = Caller {
        window: "main".into(),
        profile,
    };
    let feature = SavedGoalFeature::VerifiedOpenings;
    let open = |goal| {
        let parent = entries
            .begin_open()
            .expect("start a fresh saved goal visit");
        entries
            .accept_goal_with_applicant(&caller, parent, goal, Some(&issuer))
            .expect("open the original goal under the enrolled person");
        entries
            .change_feature(&caller, parent, feature, false, &issuer)
            .expect("enter verified openings under the enrolled person")
    };
    let personal = |child, request| personal_request(&entries, &caller, &issuer, child, request);
    let child = open(goal);
    let earlier = personal(child, history_request()).expect("read the original assessment history");
    assert!(earlier["rows"].as_array().is_some_and(|rows| {
        rows.len() == 2 && rows.iter().filter(|row| row["request"] == original).count() == 1
    }));
    assert!(earlier["next"].is_null() && digest(&earlier) == history);
    let checked = personal(child, check_request(&original)).expect("check the exact cold receipt");
    assert!(digest(&checked) == receipt && checked["decision"]["request"] == original);

    let stale_reference = original["review"]["reference"]
        .as_str()
        .expect("retained opening reference");
    entries
        .with_feature_purpose_for(
            &caller,
            child,
            feature,
            ApplicantPurpose::EmployerDiscovery,
            &issuer,
            |held| {
                assert!(held.with_employer_decisions(|_| Ok(())).is_err());
                for request in [
                    json!({"action":"search","terms":"rail engineer","continuation":null}),
                    json!({"action":"preview","reference":stale_reference}),
                ] {
                    assert!(
                        crate::campaign::ComputedPublicRead::compute_json(held, request).is_err()
                    );
                }
                Ok(())
            },
        )
        .expect("admit the discovery purpose before withholding its unavailable data");

    let replayed =
        personal(child, assess_request(&original)).expect("replay the exact cold receipt");
    assert!(digest(&replayed) == receipt);
    let mut changed = original.clone();
    let conflicting_digest = if original["reviewDigest"] == json!("ab".repeat(32)) {
        "cd"
    } else {
        "ab"
    };
    changed["reviewDigest"] = json!(conflicting_digest.repeat(32));
    assert!(matches!(
        personal(child, assess_request(&changed)),
        Err(CampaignError::RequestConflict)
    ));
    assert!(matches!(
        personal(child, check_request(&changed)),
        Err(CampaignError::RequestConflict)
    ));
    let after = personal(child, history_request())
        .expect("read history after exact and conflicting replay");
    assert!(digest(&after) == history);

    let other = open(other_goal);
    assert!(matches!(
        personal(other, check_request(&original)),
        Ok(Value::Null)
    ));
    assert!(matches!(
        personal(other, assess_request(&original)),
        Err(CampaignError::StaleRevision)
    ));
    let other_history =
        personal(other, history_request()).expect("read the separate destination history");
    assert!(
        other_history["rows"].as_array().is_some_and(Vec::is_empty)
            && other_history["next"].is_null()
    );
    println!("{READ_COMPLETE}");
}
