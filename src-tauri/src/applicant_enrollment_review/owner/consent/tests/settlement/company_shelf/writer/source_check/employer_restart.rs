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
const HANDOFF: &str = "EMPLOYER_RESTART_ORIGINALS ";
const READ_COMPLETE: &str = "EMPLOYER_RESTART_READ_COMPLETE";

mod failure_tests;

fn child(name: &str) -> (String, Command) {
    let (_, module) = module_path!().split_once("::").unwrap();
    let selector = format!("{module}::{name}");
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args([
        "--exact",
        &selector,
        "--ignored",
        "--show-output",
        "--test-threads=1",
    ]);
    (selector, command)
}

fn completed(output: Output, selector: &str) -> String {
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
        output.status.success()
            && stdout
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
        let (selector, mut writer) = child("write_original_employer_choices");
        let output = completed(writer.stdin(Stdio::null()).output().unwrap(), &selector);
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
    let (selector, mut reader) = child("read_original_employer_choices");
    let mut reader = reader
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let transferred = reader.stdin.take().unwrap().write_all(&handoff);
    drop(handoff);
    let output = reader.wait_with_output().unwrap();
    transferred.expect("transfer the original receipts to the cold reader");
    let output = completed(output, &selector);
    assert_eq!(
        output.lines().filter(|line| *line == READ_COMPLETE).count(),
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
    let namesake = install_namesake(&fixture, "https://other-alder.example/works");
    let issuer = FirstApplicantAuthority::new(fixture.config.clone());
    let saved = fixture.store();
    let control = fixture.config.join("applicant-enrollment");
    let owner = control.join("employer-exclusions.owner");
    let original = fs::read(&owner).unwrap();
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
    );
    assert!(control.join("employer-exclusions.spent").is_file());
    assert!(control.join("employer-exclusions.requests").is_file());
    let (_, detail) = fixture.read(&fixture.original, fixture.receipt);
    assert_eq!(detail.reason, REASON);
    assert_eq!(detail.check_status, CompanyCheckStatus::WrongPublisher);

    let handoff = serde_json::to_string(&evidence).unwrap();
    assert!(handoff.len() <= MAX_HANDOFF_BYTES && !handoff.contains(REASON));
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
    println!("{READ_COMPLETE}");
}
