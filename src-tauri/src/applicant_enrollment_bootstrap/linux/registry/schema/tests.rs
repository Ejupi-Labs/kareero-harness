use super::*;
use private_sqlite::{
    PreparedPair, PreparedPairCustody, PreparedPairResult, PreparedPairUse, PrivateStore,
    read_prepared_pair, write_prepared_pair,
};
use std::{
    fs::{self, File, OpenOptions},
    os::{fd::AsFd, unix::fs::OpenOptionsExt},
};

const MAIN: &str = "applicant-registry.sqlite3";
const JOURNAL: &str = "applicant-registry.sqlite3-journal";
const ORIGINAL_SCOPE: [u8; 32] = [41; 32];

struct ControlledCustody(bool);

impl PreparedPairCustody for ControlledCustody {
    fn originals_current(&self, _: PreparedPairUse) -> bool {
        self.0
    }
}

struct RegistryFiles {
    root: tempfile::TempDir,
    parent: File,
    workspace: File,
    main: File,
}

impl RegistryFiles {
    fn prepare() -> Self {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("workspace");
        let mut builder = fs::DirBuilder::new();
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700).create(&directory).unwrap();
        for name in [MAIN, JOURNAL] {
            OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(directory.join(name))
                .unwrap()
                .sync_all()
                .unwrap();
        }
        let workspace = File::open(&directory).unwrap();
        workspace.sync_all().unwrap();
        Self {
            parent: File::open(root.path()).unwrap(),
            workspace,
            main: OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
                .open(directory.join(MAIN))
                .unwrap(),
            root,
        }
    }

    fn journal(&self, writable: bool) -> File {
        OpenOptions::new()
            .read(true)
            .write(writable)
            .custom_flags(libc::O_NOFOLLOW)
            .open(self.root.path().join("workspace").join(JOURNAL))
            .unwrap()
    }

    fn pair<'a>(&'a self, journal: &'a File) -> PreparedPair<'a> {
        PreparedPair {
            main: PrivateStore {
                root_path: self.root.path(),
                root: self.parent.as_fd(),
                directory_name: "workspace",
                directory: self.workspace.as_fd(),
                leaf_name: MAIN,
                leaf: self.main.as_fd(),
            },
            journal: journal.as_fd(),
        }
    }

    fn initialize(&self, admitted: bool) -> PreparedPairResult<()> {
        let journal = self.journal(true);
        write_prepared_pair(self.pair(&journal), &ControlledCustody(admitted), |rows| {
            initialize(rows, &ORIGINAL_SCOPE)
        })
    }

    fn inactive_read(&self, scope: &[u8; 32]) -> Result<bool, PrivateStoreUnavailable> {
        let journal = self.journal(false);
        read_prepared_pair(self.pair(&journal), &ControlledCustody(true), |rows| {
            require_original_schema(rows, scope)?;
            has_no_enrollment_records(rows)
        })
    }
}

#[test]
fn initialized_original_is_empty_through_a_separate_passive_open() {
    let files = RegistryFiles::prepare();
    assert!(files.inactive_read(&ORIGINAL_SCOPE).is_err());
    assert_eq!(
        files.initialize(true),
        PreparedPairResult::CommittedCandidate(())
    );
    assert_eq!(files.inactive_read(&ORIGINAL_SCOPE), Ok(true));
    assert!(files.inactive_read(&[42; 32]).is_err());
    assert_eq!(files.initialize(true), PreparedPairResult::RolledBack);
    assert_eq!(files.inactive_read(&ORIGINAL_SCOPE), Ok(true));
}

#[test]
fn withdrawn_custody_cannot_initialize_the_prepared_pair() {
    let files = RegistryFiles::prepare();
    assert_eq!(files.initialize(false), PreparedPairResult::CheckOriginal);
    assert_eq!(files.main.metadata().unwrap().len(), 0);
    assert_eq!(files.journal(false).metadata().unwrap().len(), 0);
}

#[test]
fn an_initialized_pair_with_an_unknown_schema_stays_held() {
    let files = RegistryFiles::prepare();
    assert_eq!(
        files.initialize(true),
        PreparedPairResult::CommittedCandidate(())
    );
    let journal = files.journal(true);
    assert_eq!(
        write_prepared_pair(files.pair(&journal), &ControlledCustody(true), |rows| {
            rows.execute(
                "CREATE TABLE fixture_version (revision INTEGER NOT NULL)",
                [],
            )?;
            Ok(())
        }),
        PreparedPairResult::CommittedCandidate(())
    );
    drop(journal);
    assert!(files.inactive_read(&ORIGINAL_SCOPE).is_err());
}
