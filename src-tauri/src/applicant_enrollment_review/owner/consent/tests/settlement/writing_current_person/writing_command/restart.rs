//! Recover a completed application-command save after its writer has exited.
use super::super::store_initialization::begin_named_window_for_writing;
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
};

const EVIDENCE: &str = "writing-direction-restart-evidence.json";
const MAX_EVIDENCE: u64 = 1024 * 1024;
const TEXT: &str = "Usa frasi brevi.\nGardez les chiffres.";
const LANGUAGES: [&str; 2] = ["it", "fr-CH"];

#[derive(Clone, Copy, Eq, PartialEq)]
struct EvidenceIdentity {
    device: u64,
    inode: u64,
    length: u64,
    changed: (i64, i64),
    modified: (i64, i64),
}

impl EvidenceIdentity {
    fn read(file: &File) -> io::Result<Self> {
        let metadata = file.metadata()?;
        if !metadata.is_file()
            || metadata.uid() != unsafe { libc::geteuid() }
            || metadata.nlink() != 1
            || metadata.mode() & 0o7777 != 0o600
            || metadata.len() > MAX_EVIDENCE
        {
            return Err(io::Error::other(
                "restart evidence must be private and bounded",
            ));
        }
        Ok(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            length: metadata.len(),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
        })
    }
}

// Holding the original descriptor across the reader prevents inode reuse. A
// byte-identical copied record must never establish the parent's evidence.
struct HeldEvidence {
    file: File,
    identity: EvidenceIdentity,
    bytes: Vec<u8>,
}

impl HeldEvidence {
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

    fn same_original(&self, path: &Path) -> bool {
        let Ok(named) = Self::open(path) else {
            return false;
        };
        named.identity == self.identity
            && named.bytes == self.bytes
            && EvidenceIdentity::read(&self.file).is_ok_and(|held| held == self.identity)
    }

    fn decode(&self) -> RestartEvidence {
        serde_json::from_slice(&self.bytes).expect("valid private restart evidence")
    }
}

#[derive(Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct ProtectedObject {
    device: u64,
    inode: u64,
    mode: u32,
    links: u64,
    sha256: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RestartEvidence {
    applicant: EnrollmentReceipt,
    change: Value,
    revision: Value,
    receipt: Value,
    writer_document: Uuid,
    writer_visit: Uuid,
    enrollment_hashes: [String; 5],
    protected_hashes: BTreeMap<String, ProtectedObject>,
}

struct RestartCase {
    root: PathBuf,
    location: PathBuf,
    config: PathBuf,
}

impl RestartCase {
    fn isolated() -> Option<Self> {
        let (location, config) = isolated_application_paths()?;
        let root = location.parent()?.parent()?.to_owned();
        let uid = unsafe { libc::geteuid() };
        assert_ne!(uid, 0);
        for directory in [
            root.as_path(),
            location.parent()?,
            config.parent()?,
            &location,
        ] {
            let metadata = fs::symlink_metadata(directory).unwrap();
            assert!(
                metadata.is_dir() && metadata.uid() == uid && metadata.mode() & 0o7777 == 0o700
            );
            assert!(fs::canonicalize(directory).unwrap().as_path() == directory);
        }
        let marker = fs::symlink_metadata(root.join("owned-test-case")).unwrap();
        assert!(
            marker.is_file()
                && marker.uid() == uid
                && marker.nlink() == 1
                && marker.mode() & 0o022 == 0
        );
        let case = Self {
            root,
            location,
            config,
        };
        case.old_item();
        Some(case)
    }

    fn evidence_path(&self) -> PathBuf {
        self.root.join(EVIDENCE)
    }

    fn assert_fresh(&self) {
        let evidence = self.evidence_path();
        for path in [&self.config, &evidence] {
            assert!(
                fs::symlink_metadata(path)
                    .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
            );
        }
    }

    fn old_item(&self) {
        assert!(
            fs::read(self.location.join("old-saved-item")).unwrap()
                == b"synthetic existing saved item"
        );
    }

    fn candidate(&self, owner: ApplicantSetupReviews) -> Candidate {
        Candidate {
            owner,
            config: self.config.clone(),
            location: self.location.clone(),
        }
    }

    fn enrollment_hashes(&self) -> [String; 5] {
        let (original, preparation) = original_bytes(&self.config);
        let control = self.config.join("applicant-enrollment");
        let registry = reserved_child(&self.config, &self.location);
        [
            original,
            preparation,
            fs::read(control.join(PUBLISHED)).unwrap(),
            fs::read(registry.join("applicant-registry.sqlite3")).unwrap(),
            fs::read(registry.join("applicant-registry.sqlite3-journal")).unwrap(),
        ]
        .map(|bytes| format!("{:x}", Sha256::digest(bytes)))
    }

    fn protected_hashes(&self) -> BTreeMap<String, ProtectedObject> {
        snapshot(&self.config, &self.location)
            .into_iter()
            .map(|(path, original)| {
                let sha256 = original
                    .content
                    .map(|digest| digest.iter().map(|byte| format!("{byte:02x}")).collect());
                (
                    path.to_str().unwrap().to_owned(),
                    ProtectedObject {
                        device: original.device,
                        inode: original.inode,
                        mode: original.mode,
                        links: original.links,
                        sha256,
                    },
                )
            })
            .collect()
    }

    fn assert_only_direction_files_changed(
        &self,
        before: &BTreeMap<String, ProtectedObject>,
        after: &BTreeMap<String, ProtectedObject>,
    ) {
        let store = StorePaths::original(&self.config, &self.location);
        let paths = [
            store.record.clone(),
            store.history(),
            store.main.clone(),
            store.main.with_file_name("direction.sqlite3-journal"),
        ];
        let allowed = paths
            .iter()
            .map(|path| path.strip_prefix(&self.root).unwrap().to_str().unwrap())
            .collect::<Vec<_>>();
        assert!(
            before.keys().eq(after.keys()),
            "a direction Save introduced an unexpected name"
        );
        for (path, record) in before {
            if !allowed.contains(&path.as_str()) {
                assert!(
                    after.get(path) == Some(record),
                    "a direction Save changed unrelated storage"
                );
            }
        }
    }

    fn assert_single_save(&self, operation: Uuid) {
        let paths = StorePaths::original(&self.config, &self.location);
        let db = rusqlite::Connection::open_with_flags(
            paths.main,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let counts: (i64, i64, i64, i64) = db
            .query_row(
                "SELECT (SELECT revision FROM writing_direction_head WHERE slot=1),
                (SELECT count(*) FROM writing_direction_revisions),
                (SELECT count(*) FROM writing_direction_operations),
                (SELECT count(*) FROM writing_direction_operations WHERE operation=?1)",
                [&operation.as_bytes()[..]],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(counts, (1, 1, 1, 1));
        db.close().unwrap();
    }

    fn assert_saved(&self, evidence: &RestartEvidence) {
        assert!(original_record(&self.config).0 == evidence.applicant);
        assert_eq!(
            original_settlement_counts(&self.config, &self.location),
            [1, 1, 1, 1]
        );
        assert!(
            self.enrollment_hashes() == evidence.enrollment_hashes,
            "original enrollment changed"
        );
        self.assert_single_save(non_nil(&evidence.change["operation"]));
        assert!(
            self.protected_hashes() == evidence.protected_hashes,
            "protected storage changed"
        );
        self.old_item();
    }
}

fn run_child(name: &str, phase: &str) {
    let (_, module) = module_path!().split_once("::").unwrap();
    let test = format!("{module}::{name}");
    let output = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            &test,
            "--ignored",
            "--show-output",
            "--test-threads=1",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let lines = stdout.lines().chain(stderr.lines()).collect::<Vec<_>>();
    let entered = format!("KAREERO_WRITING_CHILD {phase}-entered");
    let completed = format!("KAREERO_WRITING_CHILD {phase}-complete");
    let marker_positions = |marker: &str| {
        lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| (*line == marker).then_some(index))
            .collect::<Vec<_>>()
    };
    let entry = marker_positions(&entered);
    let completion = marker_positions(&completed);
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
                == 1
            && entry.len() == 1
            && completion.len() == 1
            && entry[0] < completion[0],
        "the separate {phase} child did not complete exactly once"
    );
}

#[test]
fn lost_writing_reply_recovers_the_original_source_after_writer_exit() {
    let Some(case) = RestartCase::isolated() else {
        return;
    };
    case.assert_fresh();
    eprintln!("WRITING_COMMAND_FIXTURE_ENTERED");
    run_child("write_direction_before_process_exit", "writer");
    let original = HeldEvidence::open(&case.evidence_path()).unwrap();
    let evidence = original.decode();
    case.assert_saved(&evidence);
    run_child("read_direction_after_writer_exit", "reader");
    assert!(
        original.same_original(&case.evidence_path()),
        "private restart evidence changed identity or contents"
    );
    case.assert_saved(&evidence);
    eprintln!("KAREERO_WRITING_CHECK fresh-reader confirmed=1 sources=1");
}

#[test]
#[ignore = "started by the separate-process writing command case"]
fn write_direction_before_process_exit() {
    let case = RestartCase::isolated().expect("marked isolated writing case");
    case.assert_fresh();
    eprintln!("KAREERO_WRITING_CHILD writer-entered");
    let old_item = case.location.join("old-saved-item");
    let old_item = old_item.strip_prefix(&case.root).unwrap().to_str().unwrap();
    let existing_item = case.protected_hashes().remove(old_item).unwrap();
    let owner = ApplicantSetupReviews::default();
    let (_, proposal) = begin_named_window_for_writing(&owner, &case.location, &case.config);
    let (
        NamedEnrollmentResult::Confirmed {
            receipt: applicant,
            restart_verified: true,
            ..
        },
        Some(true),
    ) = owner.confirm_named_with_writing(&case.config, &case.location, proposal.review_id)
    else {
        panic!("the first reviewed writing confirmation must establish empty storage");
    };
    let enrollment_hashes = case.enrollment_hashes();
    let before = case.protected_hashes();
    assert!(before.get(old_item) == Some(&existing_item));
    let candidate = case.candidate(owner);
    let document = candidate.document();
    let pane = candidate.open(document, &Attempt::new(1));
    assert!(pane.snapshot == empty_snapshot());
    assert!(
        case.protected_hashes() == before,
        "opening the empty store changed storage"
    );
    let operation = Uuid::new_v4();
    let intended = change(operation, "create", None, TEXT, &LANGUAGES);
    let mut closed = false;
    let response = candidate.ask_with(pane.change("commit", &intended), |point| {
        if point == CommandPoint::Store(WritingStorePoint::SuccessorClosed) {
            assert!(!closed);
            closed = true;
        }
        Ok(())
    });
    assert!(closed && response["kind"] == "settled");
    let receipt = response["receipt"].clone();
    let revision = receipt["revision"].clone();
    assert!(
        receipt["change"] == intended
            && revision["text"] == TEXT
            && revision["languages"] == json!(LANGUAGES)
    );
    assert!(revision["state"] == "current");
    let (direction, ordinal) = revision["id"].as_str().unwrap().split_once(':').unwrap();
    assert!(!Uuid::parse_str(direction).unwrap().is_nil() && ordinal == "1");
    assert!(
        response["snapshot"]
            == snapshot_value(revision.clone(), Vec::new(), Value::Null, intended.clone())
    );
    // Keep an independent expected receipt privately; the application caller
    // drops the successful response and does not issue Check or another Save.
    drop(response);
    case.assert_single_save(operation);
    let protected_hashes = case.protected_hashes();
    case.assert_only_direction_files_changed(&before, &protected_hashes);
    let evidence = RestartEvidence {
        applicant,
        change: intended,
        revision,
        receipt,
        writer_document: document,
        writer_visit: pane.visit,
        enrollment_hashes,
        protected_hashes,
    };
    case.assert_saved(&evidence);
    drop(candidate);
    let bytes = serde_json::to_vec(&evidence).unwrap();
    assert!(bytes.len() as u64 <= MAX_EVIDENCE);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(case.evidence_path())
        .unwrap();
    file.write_all(&bytes).unwrap();
    file.sync_all().unwrap();
    File::open(&case.root).unwrap().sync_all().unwrap();
    case.old_item();
    eprintln!("KAREERO_WRITING_CHILD writer-complete");
}

#[test]
#[ignore = "started after the writing command's original process has exited"]
fn read_direction_after_writer_exit() {
    let case = RestartCase::isolated().expect("marked isolated writing case");
    eprintln!("KAREERO_WRITING_CHILD reader-entered");
    let before = case.protected_hashes();
    let candidate = case.candidate(ApplicantSetupReviews::default());
    let document = candidate.document();
    let pane = candidate.open(document, &Attempt::new(1));
    // Discover the exact original operation from the actual new visit. The
    // private writer record has not been opened and no operation was supplied.
    let recent = pane.snapshot["recentChange"].clone();
    let current = pane.snapshot["current"].clone();
    assert!(recent.is_object() && current.is_object());
    assert!(recent["action"] == "create" && recent["base"].is_null());
    assert!(recent["text"] == current["text"] && recent["languages"] == current["languages"]);
    assert!(pane.snapshot["pending"].is_null() && pane.snapshot["previous"] == json!([]));
    let checked = candidate.ask(pane.change("check", &recent));
    assert!(checked["kind"] == "settled" && checked["receipt"]["change"] == recent);
    let revision = checked["receipt"]["revision"].clone();
    assert!(revision == current && checked["snapshot"] == pane.snapshot);
    let source = candidate.ask(pane.source(revision["id"].as_str().unwrap()));
    assert!(source["kind"] == "available" && source["revision"] == revision);
    // Only after the user-facing discovery and Check/Source round trip may
    // the test compare its results with the writer's private expectations.
    let original = HeldEvidence::open(&case.evidence_path()).unwrap();
    let evidence = original.decode();
    assert!(document != evidence.writer_document && pane.visit != evidence.writer_visit);
    assert!(
        recent == evidence.change
            && revision == evidence.revision
            && checked["receipt"] == evidence.receipt
    );
    assert!(
        source["revision"]["text"] == TEXT && source["revision"]["languages"] == json!(LANGUAGES)
    );
    assert!(candidate.ask(pane.target("retire_visit"))["kind"] == "retired");
    assert!(
        case.protected_hashes() == before,
        "the fresh reader changed protected storage"
    );
    case.assert_saved(&evidence);
    assert!(original.same_original(&case.evidence_path()));
    eprintln!("KAREERO_WRITING_CHILD reader-complete");
}
