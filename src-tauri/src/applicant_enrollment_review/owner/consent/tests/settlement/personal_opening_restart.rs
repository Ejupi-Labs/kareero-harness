//! Reopen actual personal assessments after the writer's process has exited.
use super::*;
use crate::{
    applicant_enrollment_commands::EnrollmentReceipt,
    saved_goal_entries::{
        ApplicantSelection, PersonalOpeningEvidence, write_personal_opening_cycle,
    },
};
use std::{
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
};

const EVIDENCE: &str = "personal-opening-restart-evidence.json";
const MAX_EVIDENCE: u64 = 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
struct EvidenceIdentity {
    device: u64,
    inode: u64,
    length: u64,
    changed: (i64, i64),
    modified: (i64, i64),
}

impl EvidenceIdentity {
    fn read(file: &File) -> io::Result<Self> {
        let meta = file.metadata()?;
        if !meta.is_file()
            || meta.uid() != unsafe { libc::geteuid() }
            || meta.nlink() != 1
            || meta.mode() & 0o7777 != 0o600
            || meta.len() > MAX_EVIDENCE
        {
            return Err(io::Error::other(
                "restart evidence is not private and bounded",
            ));
        }
        Ok(Self {
            device: meta.dev(),
            inode: meta.ino(),
            length: meta.len(),
            changed: (meta.ctime(), meta.ctime_nsec()),
            modified: (meta.mtime(), meta.mtime_nsec()),
        })
    }
}

struct RetainedEvidence {
    file: File,
    identity: EvidenceIdentity,
    bytes: Vec<u8>,
}

impl RetainedEvidence {
    fn open(path: &Path) -> io::Result<Self> {
        let mut file = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        let identity = EvidenceIdentity::read(&file)?;
        let mut bytes = Vec::new();
        (&mut file).take(MAX_EVIDENCE + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != identity.length || EvidenceIdentity::read(&file)? != identity {
            return Err(io::Error::other("restart evidence changed during reading"));
        }
        Ok(Self {
            file,
            identity,
            bytes,
        })
    }

    fn matches_named_original(&self, path: &Path) -> bool {
        let Ok(named) = Self::open(path) else {
            return false;
        };
        // The retained descriptor keeps its inode alive throughout the child's
        // read. Even a byte-identical substitute cannot have this identity.
        named.identity == self.identity
            && named.bytes == self.bytes
            && EvidenceIdentity::read(&self.file).is_ok_and(|held| held == self.identity)
    }
}

#[test]
fn same_byte_evidence_replacement_is_not_the_retained_original() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join(EVIDENCE);
    let bytes = b"synthetic restart evidence";
    let write = || {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .unwrap();
        file.write_all(bytes).unwrap();
    };
    write();
    let original = RetainedEvidence::open(&path).unwrap();
    assert!(original.matches_named_original(&path));
    fs::rename(&path, temp.path().join("parked-original")).unwrap();
    write();
    assert!(fs::read(&path).unwrap() == bytes);
    assert!(!original.matches_named_original(&path));
}

struct RestartCase {
    root: PathBuf,
    profile: PathBuf,
    config: PathBuf,
}

impl RestartCase {
    fn isolated() -> Option<Self> {
        let (profile, config) = isolated_application_paths()?;
        let root = profile.parent()?.parent()?.to_owned();
        let owner = unsafe { libc::geteuid() };
        for directory in [
            root.as_path(),
            profile.parent()?,
            config.parent()?,
            profile.as_path(),
        ] {
            let meta = fs::symlink_metadata(directory).unwrap();
            assert!(meta.is_dir() && meta.uid() == owner && meta.mode() & 0o7777 == 0o700);
            assert_eq!(fs::canonicalize(directory).unwrap().as_path(), directory);
        }
        let marker = fs::symlink_metadata(root.join("owned-test-case")).unwrap();
        assert!(
            marker.is_file()
                && marker.uid() == owner
                && marker.nlink() == 1
                && marker.mode() & 0o022 == 0
        );
        let case = Self {
            root,
            profile,
            config,
        };
        case.assert_old_saved_item();
        Some(case)
    }

    fn assert_old_saved_item(&self) {
        assert!(
            fs::read(self.profile.join("old-saved-item")).unwrap()
                == b"synthetic existing saved item",
            "existing saved item changed"
        );
    }

    fn settled(&self) -> SettledCase {
        let settlement = self.config.join("applicant-enrollment").join(PUBLISHED);
        let body = completed_body(&settlement).unwrap();
        let enrolled = &body["enrollment"];
        let receipt: EnrollmentReceipt =
            serde_json::from_value(enrolled["receipt"].clone()).unwrap();
        let child = Uuid::parse_str(enrolled["writing_child"].as_str().unwrap()).unwrap();
        let registry = reserved_child(&self.config, &self.profile);
        let writing = registry.join(format!("applicant-writing-{}", child.simple()));
        assert_eq!(fs::canonicalize(&writing).unwrap(), writing);
        assert_eq!(
            to_value(ObjectWitness::original(&File::open(&writing).unwrap(), true).unwrap())
                .unwrap(),
            enrolled["writing_original"]
        );
        SettledCase {
            selected: ApplicantSelection {
                applicant_id: receipt.applicant_id,
                enrollment_generation: receipt.enrollment_generation,
                selection_generation: receipt.selection_generation,
            },
            writing,
            registry,
            settlement,
        }
    }

    fn evidence(&self) -> (RetainedEvidence, PersonalOpeningEvidence) {
        let record = RetainedEvidence::open(&self.root.join(EVIDENCE)).unwrap();
        let evidence = serde_json::from_slice(&record.bytes).unwrap();
        (record, evidence)
    }
}

struct SettledCase {
    selected: ApplicantSelection,
    writing: PathBuf,
    registry: PathBuf,
    settlement: PathBuf,
}

impl SettledCase {
    fn originals(&self, config: &Path) -> Vec<Vec<u8>> {
        let (origin, control) = original_bytes(config);
        vec![
            origin,
            control,
            fs::read(&self.settlement).unwrap(),
            fs::read(self.registry.join("applicant-registry.sqlite3")).unwrap(),
            fs::read(self.registry.join("applicant-registry.sqlite3-journal")).unwrap(),
        ]
    }
}

fn run_child(name: &str) {
    let (_, module) = module_path!().split_once("::").unwrap();
    let test = format!("{module}::{name}");
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", &test, "--ignored", "--test-threads=1"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let passed_test = format!("test {test} ... ok");
    assert!(
        output.status.success()
            && stdout
                .lines()
                .filter(|line| *line == passed_test.as_str())
                .count()
                == 1
            && stdout
                .lines()
                .filter(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;"))
                .count()
                == 1,
        "the separate child {name} did not complete exactly once"
    );
}

#[test]
fn retained_opening_receipts_reopen_after_the_original_process_has_exited() {
    let Some(case) = RestartCase::isolated() else {
        return;
    };
    assert!(
        fs::symlink_metadata(case.root.join(EVIDENCE))
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    );
    run_child("write_personal_openings_before_process_exit");
    case.assert_old_saved_item();
    let settled = case.settled();
    let originals = settled.originals(&case.config);
    let (writer_evidence, evidence) = case.evidence();
    evidence.assert_files(&case.profile, &settled.writing);
    run_child("read_personal_openings_in_a_new_process");
    assert!(writer_evidence.matches_named_original(&case.root.join(EVIDENCE)));
    evidence.assert_files(&case.profile, &settled.writing);
    assert!(
        settled.originals(&case.config) == originals,
        "original enrollment changed"
    );
    assert_eq!(
        original_settlement_counts(&case.config, &case.profile),
        [1, 1, 1, 1]
    );
    case.assert_old_saved_item();
    eprintln!("KAREERO_ACCOUNT_CHECK fresh-reader receipts=3 originals=4");
}

#[test]
#[ignore = "launched by the separate-process personal assessment test"]
fn write_personal_openings_before_process_exit() {
    let case = RestartCase::isolated().expect("marked isolated applicant case");
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &case.profile, &case.config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = reviews.confirm_named(&case.config, &case.profile, original.review_id)
    else {
        panic!("expected a positively settled first applicant")
    };
    let settled = case.settled();
    assert_eq!(settled.selected.applicant_id, receipt.applicant_id);
    assert_eq!(
        settled.selected.enrollment_generation,
        receipt.enrollment_generation
    );
    assert_eq!(
        settled.selected.selection_generation,
        receipt.selection_generation
    );
    let originals = settled.originals(&case.config);
    let evidence = write_personal_opening_cycle(
        &case.profile,
        &case.config,
        &settled.writing,
        settled.selected,
    );
    evidence.assert_files(&case.profile, &settled.writing);
    assert_eq!(settled.originals(&case.config), originals);
    let bytes = serde_json::to_vec(&evidence).unwrap();
    assert!(bytes.len() as u64 <= MAX_EVIDENCE);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(case.root.join(EVIDENCE))
        .unwrap();
    file.write_all(&bytes).unwrap();
    file.sync_all().unwrap();
    File::open(&case.root).unwrap().sync_all().unwrap();
    case.assert_old_saved_item();
}

#[test]
#[ignore = "launched after the original assessment writer has exited"]
fn read_personal_openings_in_a_new_process() {
    let case = RestartCase::isolated().expect("marked isolated applicant case");
    let settled = case.settled();
    let originals = settled.originals(&case.config);
    let (record, evidence) = case.evidence();
    evidence.recover(
        &case.profile,
        &case.config,
        &settled.writing,
        settled.selected,
    );
    assert_eq!(settled.originals(&case.config), originals);
    assert!(record.matches_named_original(&case.root.join(EVIDENCE)));
    case.assert_old_saved_item();
}
