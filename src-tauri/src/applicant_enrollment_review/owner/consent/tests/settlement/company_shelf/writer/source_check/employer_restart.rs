//! Reopen the real saved-employer decisions after the fixture writer has exited.
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::OriginalContinuity, saved_goal_entries::Entries,
};
use sha2::{Digest, Sha256};
use std::{
    io::{Write, stdin},
    os::unix::fs::MetadataExt,
    process::{Command, Output, Stdio},
};

const MAX_HANDOFF_BYTES: usize = 8 * 1024;
const MAX_FAILURE_BYTES: usize = 1024 * 1024;
const HANDOFF: &str = "EMPLOYER_RESTART_ORIGINALS ";
const READ_COMPLETE: &str = "EMPLOYER_RESTART_READ_COMPLETE";
const DRAFTS_WRITTEN: &str = "OPEN_APPLICATION_RESTART_WRITE_COMPLETE revisions=2";
const DRAFTS_READ: &str = "OPEN_APPLICATION_RESTART_READ_COMPLETE revisions=2";
const CHILD_FAILURE: &str = "EMPLOYER_CHILD_FAILURE";
const FAILED_RESULT: &str = "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; ";

mod failure_tests;

#[derive(Clone, Copy)]
enum RestartChild {
    Writer,
    Reader,
}

impl RestartChild {
    fn stage(self) -> &'static str {
        match self {
            Self::Writer => "writer",
            Self::Reader => "reader",
        }
    }

    fn selector(self) -> String {
        let (_, module) = module_path!().split_once("::").unwrap();
        let test = match self {
            Self::Writer => "write_original_employer_choices",
            Self::Reader => "read_original_employer_choices",
        };
        format!("{module}::{test}")
    }
}

fn child(role: RestartChild) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args([
        "--exact",
        &role.selector(),
        "--ignored",
        "--show-output",
        "--test-threads=1",
    ]);
    command
}

fn decimal(value: &str, digits: usize) -> bool {
    !value.is_empty()
        && value.len() <= digits
        && (value.len() == 1 || !value.starts_with('0'))
        && value.bytes().all(|byte| byte.is_ascii_digit())
}

fn failed_summary(line: &str) -> Option<()> {
    let (filtered, duration) = line
        .strip_prefix(FAILED_RESULT)?
        .split_once(" filtered out; finished in ")?;
    let (seconds, fraction) = duration.strip_suffix('s')?.split_once('.')?;
    (decimal(filtered, 9)
        && decimal(seconds, 9)
        && fraction.len() == 2
        && fraction.bytes().all(|byte| byte.is_ascii_digit()))
    .then_some(())
}

fn panic_location(line: &str, selector: &str) -> Option<(&'static str, u16)> {
    let after_test = line
        .strip_prefix("thread '")?
        .strip_prefix(selector)?
        .strip_prefix('\'')?;
    let location = if let Some(after_open) = after_test.strip_prefix(" (") {
        let (thread, location) = after_open.split_once(") panicked at ")?;
        if !decimal(thread, 9) || thread == "0" {
            return None;
        }
        location
    } else {
        after_test.strip_prefix(" panicked at ")?
    };
    let (path, position) = location.strip_suffix(':')?.split_once(':')?;
    let (line, column) = position.split_once(':')?;
    let path = path.strip_prefix("src-tauri/").unwrap_or(path);
    let source = match path {
        "src/saved_goal_entries/feature/company_records/employer_tests.rs" => "employer-choice",
        "src/saved_goal_entries/feature/company_records/employer_tests/open_application_visit.rs" => {
            "employer-choice"
        }
        concat!(
            "src/applicant_enrollment_review/owner/consent/tests/settlement/company_shelf/",
            "writer/source_check/employer_restart.rs"
        ) => "employer-restart",
        concat!(
            "src/applicant_enrollment_review/owner/consent/tests/settlement/company_shelf/",
            "writer/source_check.rs"
        ) => "source-check",
        _ => return None,
    };
    if !decimal(line, 4) || !decimal(column, 3) {
        return None;
    }
    let line = line.parse().ok()?;
    let column: u16 = column.parse().ok()?;
    ((1..=1024).contains(&line) && (1..=256).contains(&column)).then_some((source, line))
}

fn child_failure(output: &Output, role: RestartChild) -> Option<String> {
    if output.status.code()? == 0
        || !output.stderr.is_empty()
        || output.stdout.len() > MAX_FAILURE_BYTES
        || !output.stdout.ends_with(b"\n")
    {
        return None;
    }
    let selector = role.selector();
    let stdout = std::str::from_utf8(&output.stdout).ok()?;
    if [
        CHILD_FAILURE,
        HANDOFF.trim_end(),
        READ_COMPLETE,
        DRAFTS_WRITTEN,
        DRAFTS_READ,
        "KAREERO_EMPLOYER_STORE_CHECK",
    ]
    .into_iter()
    .any(|marker| stdout.contains(marker))
    {
        return None;
    }
    let mut lines = stdout.lines().filter(|line| !line.is_empty());
    if lines.next()? != "running 1 test" || lines.next()? != format!("test {selector} ... FAILED") {
        return None;
    }
    // With --show-output libtest includes an empty success section on failure.
    match lines.next()? {
        "failures:" => {}
        "successes:" if lines.next()? == "successes:" && lines.next()? == "failures:" => {}
        _ => return None,
    }
    if lines.next()? != format!("---- {selector} stdout ----") {
        return None;
    }
    let mut panic = None;
    for line in lines.by_ref() {
        if line == "failures:" {
            break;
        }
        if ["running ", "test ", "---- ", "successes:"]
            .into_iter()
            .any(|heading| line.starts_with(heading))
        {
            return None;
        }
        if line.contains(" panicked at ") {
            if panic.is_some() {
                return None;
            }
            panic = Some(panic_location(line, &selector)?);
        }
    }
    if lines.next()? != format!("    {selector}") {
        return None;
    }
    failed_summary(lines.next()?)?;
    if lines.next().is_some() {
        return None;
    }
    let (source, line) = panic?;
    Some(format!("{CHILD_FAILURE} {} {source} {line}", role.stage()))
}

fn completed(output: Output, role: RestartChild) -> String {
    if !output.status.success() {
        if let Some(marker) = child_failure(&output, role) {
            println!("{marker}");
        }
        panic!("an exact employer restart child failed");
    }
    let selector = role.selector();
    let stdout = String::from_utf8(output.stdout).expect("fixture child stdout is UTF-8");
    let test = format!("test {selector} ... ok");
    let header = format!("---- {selector} stdout ----\n");
    let (beginning, captured) = stdout
        .split_once(&header)
        .expect("the exact employer restart observation was captured");
    let (observed, result) = captured
        .split_once("\ntest result: ")
        .expect("the exact employer restart result was captured");
    assert!(
        stdout
            .lines()
            .filter(|line| *line == "running 1 test")
            .count()
            == 1
            && beginning
                .lines()
                .filter(|line| *line == test.as_str())
                .count()
                == 1
            && stdout
                .lines()
                .filter(|line| line.starts_with("---- "))
                .count()
                == 1
            && result.starts_with("ok. 1 passed; 0 failed; 0 ignored;"),
        "an exact employer restart child failed"
    );
    observed.to_owned()
}

#[derive(Eq, PartialEq)]
struct OriginalObject {
    path: PathBuf,
    identity: (u64, u64, u32, u32, u32),
    sizes: (u64, u64),
    changes: (i64, i64, i64, i64),
    content: Option<[u8; 32]>,
}

fn original_objects(
    path: &Path,
    contents: &OriginalContinuity,
    originals: &mut Vec<OriginalObject>,
) {
    let metadata = fs::symlink_metadata(path).unwrap();
    let content = if metadata.is_file() {
        let mut file = File::open(path).unwrap();
        contents.observe_database(&file).unwrap();
        let mut digest = Sha256::new();
        let mut buffer = [0; 8192];
        loop {
            let count = file.read(&mut buffer).unwrap();
            if count == 0 {
                break;
            }
            digest.update(&buffer[..count]);
        }
        Some(digest.finalize().into())
    } else {
        assert!(metadata.is_dir(), "unexpected disposable-account object");
        contents.observe(&File::open(path).unwrap(), false).unwrap();
        let mut children = fs::read_dir(path)
            .unwrap()
            .map(|child| child.unwrap().path())
            .collect::<Vec<_>>();
        children.sort_unstable();
        for child in children {
            original_objects(&child, contents, originals);
        }
        None
    };
    originals.push(OriginalObject {
        path: path.to_path_buf(),
        identity: (
            metadata.dev(),
            metadata.ino(),
            metadata.mode(),
            metadata.uid(),
            metadata.gid(),
        ),
        sizes: (metadata.len(), metadata.nlink()),
        changes: (
            metadata.mtime(),
            metadata.mtime_nsec(),
            metadata.ctime(),
            metadata.ctime_nsec(),
        ),
        content,
    });
}

fn snapshot(profile: &Path, config: &Path) -> (OriginalContinuity, Vec<OriginalObject>) {
    let watch = OriginalContinuity::new().unwrap();
    let mut originals = Vec::new();
    original_objects(profile, &watch, &mut originals);
    original_objects(config, &watch, &mut originals);
    assert!(
        watch.current(),
        "the disposable originals changed while observed"
    );
    (watch, originals)
}

pub(super) fn prove(profile: &Path, config: &Path) {
    let handoff = {
        let role = RestartChild::Writer;
        let output = completed(child(role).stdin(Stdio::null()).output().unwrap(), role);
        assert_eq!(
            output
                .lines()
                .filter(|line| *line == DRAFTS_WRITTEN)
                .count(),
            1
        );
        let mut handoffs = output.lines().filter_map(|line| line.strip_prefix(HANDOFF));
        let handoff = handoffs
            .next()
            .expect("the original writer supplied its handoff");
        assert!(handoff.len() <= MAX_HANDOFF_BYTES && handoffs.next().is_none());
        handoff.as_bytes().to_vec()
    };

    // The writer is reaped. The private evidence crosses only this pipe.
    // The fresh child must acquire new selectors from its own goal entry.
    let (observed, originals) = snapshot(profile, config);
    let role = RestartChild::Reader;
    let mut reader = child(role)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let transferred = reader.stdin.take().unwrap().write_all(&handoff);
    drop(handoff);
    let output = completed(reader.wait_with_output().unwrap(), role);
    transferred.expect("transfer the original receipts to the cold reader");
    assert_eq!(
        output.lines().filter(|line| *line == READ_COMPLETE).count(),
        1
    );
    assert_eq!(
        output.lines().filter(|line| *line == DRAFTS_READ).count(),
        1
    );
    let (_, afterward) = snapshot(profile, config);
    assert!(
        observed.current(),
        "the cold reader changed a held original object"
    );
    assert!(
        afterward == originals,
        "the cold reader changed disposable account or profile material"
    );
}

#[test]
#[ignore = "launched as the disposable-account employer decision writer"]
fn write_original_employer_choices() {
    let source = "https://alder.example/works";
    let fixture =
        OriginalSourceFixture::install_page(source, source, Some("Trade register: Synthetic 47"))
            .expect("marked isolated employer account");
    let distinct = PROOF.replace(r#""qualifier":null"#, r#""qualifier":"/works""#);
    let namesake = install_namesake(&fixture, "https://other-alder.example/works", &distinct);
    let issuer = FirstApplicantAuthority::new(fixture.config.clone());
    let saved = fixture.store();
    let control = fixture.config.join("applicant-enrollment");
    let owner = control.join("employer-exclusions.owner");
    let original = fs::read(&owner).unwrap();
    let unused: serde_json::Value = serde_json::from_slice(&original).unwrap();
    assert!(unused["phase"]["state"] == "unused");
    assert!(!control.join("employer-exclusions.spent").exists());
    assert!(!control.join("employer-exclusions.requests").exists());
    let evidence = Entries::prove_original_employer_choice(
        &fixture.location,
        &issuer,
        [fixture.receipt, namesake],
        REASON,
        || {
            assert_eq!(fixture.store(), saved);
            assert_eq!(fs::read(&owner).unwrap(), original);
            assert!(!control.join("employer-exclusions.spent").exists());
            assert!(!control.join("employer-exclusions.requests").exists());
        },
        &owner,
        |include_company_pair| {
            snapshot(&fixture.location, &fixture.config)
                .1
                .into_iter()
                .filter(|object| {
                    include_company_pair
                        || ![
                            fixture.pair.join("followed-companies.sqlite3"),
                            fixture.pair.join("followed-companies.sqlite3-journal"),
                        ]
                        .contains(&object.path)
                })
                .collect::<Vec<_>>()
        },
    );
    assert!(control.join("employer-exclusions.spent").is_file());
    assert!(control.join("employer-exclusions.requests").is_file());
    let (_, detail) = fixture.read(&fixture.original, fixture.receipt);
    assert_eq!(detail.reason, REASON);
    assert_eq!(detail.check_status, CompanyCheckStatus::WrongPublisher);

    let handoff = serde_json::to_string(&evidence).unwrap();
    assert!(handoff.len() <= MAX_HANDOFF_BYTES && !handoff.contains(REASON));
    println!("{DRAFTS_WRITTEN}");
    println!("{HANDOFF}{handoff}");
}

#[test]
#[ignore = "launched after the disposable-account employer writer has exited"]
fn read_original_employer_choices() {
    let (profile, config) = isolated_application_paths().expect("marked isolated employer account");
    let mut bytes = Vec::new();
    stdin()
        .lock()
        .take(MAX_HANDOFF_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .unwrap();
    assert!(!bytes.is_empty() && bytes.len() <= MAX_HANDOFF_BYTES);
    let evidence = serde_json::from_slice(&bytes).unwrap();
    let issuer = FirstApplicantAuthority::new(config);
    Entries::prove_cold_employer_choice(&profile, &issuer, evidence);
    println!("{DRAFTS_READ}");
    println!("{READ_COMPLETE}");
}
