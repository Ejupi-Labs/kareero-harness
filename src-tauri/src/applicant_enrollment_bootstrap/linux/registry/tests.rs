use super::*;
use private_sqlite::PreparedPairUse;
use std::{
    fs::{self, OpenOptions},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
};

struct ControlledOriginal;

impl PreparedPairCustody for ControlledOriginal {
    fn originals_current(&self, _: PreparedPairUse) -> bool {
        true
    }
}

struct OriginalWorkspace {
    at: tempfile::TempDir,
    parent: File,
    directory: File,
    main: File,
    control: ControlOrigin,
    main_original: ObjectWitness,
    journal_original: ObjectWitness,
}

impl OriginalWorkspace {
    fn new() -> Self {
        let at = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let parent = File::open(at.path()).unwrap();
        let directory_path = at.path().join("workspace");
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory_path)
            .unwrap();
        let directory = File::open(&directory_path).unwrap();
        let control_file = Self::create(&at.path().join("control"));
        Self::create(&directory_path.join("applicant-registry.sqlite3"));
        Self::create(&directory_path.join("applicant-registry.sqlite3-journal"));
        directory.sync_all().unwrap();
        parent.sync_all().unwrap();
        let main = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(directory_path.join("applicant-registry.sqlite3"))
            .unwrap();
        let control = ControlOrigin {
            owner: [1; 16],
            principal: unsafe { libc::geteuid() },
            control: ObjectWitness::original(&control_file, false).unwrap(),
            control_parent: ObjectWitness::original(&parent, true).unwrap(),
            workspace: ObjectWitness::original(&directory, true).unwrap(),
        };
        let witness = |name: &str| {
            let leaf = File::open(directory_path.join(name)).unwrap();
            ObjectWitness::original(&leaf, false).unwrap()
        };
        Self {
            main_original: witness("applicant-registry.sqlite3"),
            journal_original: witness("applicant-registry.sqlite3-journal"),
            at,
            parent,
            directory,
            main,
            control,
        }
    }

    fn create(path: &Path) -> File {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .unwrap();
        file.sync_all().unwrap();
        file
    }

    fn journal(&self, write: bool) -> File {
        OpenOptions::new()
            .read(true)
            .write(write)
            .custom_flags(libc::O_NOFOLLOW)
            .open(
                self.at
                    .path()
                    .join("workspace/applicant-registry.sqlite3-journal"),
            )
            .unwrap()
    }

    fn pair<'a>(&'a self, journal: &'a File) -> OriginalRegistryPair<'a> {
        OriginalRegistryPair {
            control: &self.control,
            parent_path: self.at.path(),
            parent: &self.parent,
            workspace_name: "workspace",
            workspace: &self.directory,
            main: &self.main,
            journal,
            recorded: RecordedPair {
                parent: &self.control.control_parent,
                main: &self.main_original,
                journal: &self.journal_original,
            },
        }
    }

    fn create_reserved_child(&self, id: Uuid) -> File {
        let path = self
            .at
            .path()
            .join("workspace")
            .join(format!("applicant-writing-{}", id.simple()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        File::open(path).unwrap()
    }
}

fn confirmed<T>(result: PreparedPairResult<T>) -> T {
    match result {
        PreparedPairResult::CommittedCandidate(value) => value,
        PreparedPairResult::RolledBack => panic!("the named transaction rolled back"),
        PreparedPairResult::CheckOriginal => panic!("the named transaction held on its original"),
    }
}

fn active(receipt: &EnrollmentReceipt) -> ApplicantContext {
    ApplicantContext::Existing {
        applicant: *receipt.applicant_id.as_bytes(),
        enrollment: *receipt.enrollment_generation.as_bytes(),
        selection: *receipt.selection_generation.as_bytes(),
    }
}

fn reviewed(operation: u8, applicant: u8, expected: ApplicantContext) -> ReviewedPreparation {
    ReviewedPreparation {
        operation: [operation; 16],
        review: [14; 16],
        applicant: [applicant; 16],
        intent_digest: [operation; 32],
        expected,
    }
}

fn proof<'a>(owner: &'a [u8; 16], original: &'a ReviewedPreparation) -> OwnedOperation<'a> {
    OwnedOperation {
        operation: Uuid::from_bytes(original.operation),
        owner,
        intent: &original.intent_digest,
        applicant: Uuid::from_bytes(original.applicant),
    }
}

#[test]
fn same_display_original_receipt_keeps_b_selected_until_deliberate_return_to_a() {
    let mut files = OriginalWorkspace::new();
    let owner_a = [31; 16];
    let owner_b = [32; 16];
    files.control.owner = owner_a;
    let mut a = reviewed(
        41,
        51,
        ApplicantContext::DistinctNew {
            proof_generation: [11; 16],
        },
    );
    let code = "5b5b5b-5b5b5b";
    let presentation = ApplicantReviewPresentation::from_original(
        Uuid::from_bytes([91; 16]),
        "Same".into(),
        code.into(),
    )
    .unwrap();
    a.intent_digest = presentation
        .original_intent(
            &a,
            files.control.principal,
            &ObjectWitness::original(&files.parent, true).unwrap(),
        )
        .unwrap();
    let journal = files.journal(true);
    let writer = files.pair(&journal);
    confirmed(writer.initialize(&ControlledOriginal));
    drop(journal);
    let journal = files.journal(false);
    assert_eq!(
        files
            .pair(&journal)
            .read_initialized_empty(&ControlledOriginal),
        Ok(true)
    );
    drop(journal);
    let journal = files.journal(true);
    let writer = files.pair(&journal);
    let a_reservation =
        confirmed(writer.reserve_writing_namespace(&ControlledOriginal, &owner_a, &a));
    let a_child = a_reservation.child_id();
    let competing = reviewed(
        45,
        55,
        ApplicantContext::DistinctNew {
            proof_generation: [12; 16],
        },
    );
    assert!(matches!(
        writer.reserve_writing_namespace(&ControlledOriginal, &owner_b, &competing),
        PreparedPairResult::RolledBack
    ));
    let a_root = confirmed(writer.create_writing_namespace(
        &ControlledOriginal,
        &files.journal(false),
        a_reservation,
    ));
    let a_original =
        confirmed(writer.commit_enrollment(&ControlledOriginal, &a_root, "Same", code));
    let evidence = OriginalEnrollment {
        presentation: presentation.review_id,
        preparation_digest: [0; 32],
        writing_child: a_child,
        writing_original: a_root.original().clone(),
        receipt: a_original.clone(),
    };
    assert!(matches!(
        writer.commit_enrollment(&ControlledOriginal, &a_root, "Same", code),
        PreparedPairResult::RolledBack
    ));
    let b = reviewed(42, 52, active(&a_original));
    let b_reservation =
        confirmed(writer.reserve_writing_namespace(&ControlledOriginal, &owner_b, &b));
    assert_ne!(b_reservation.child_id(), a_child);
    let b_root = confirmed(writer.create_writing_namespace(
        &ControlledOriginal,
        &files.journal(false),
        b_reservation,
    ));
    let b_original = confirmed(writer.commit_enrollment(&ControlledOriginal, &b_root, "Same", "B"));
    drop(journal);

    let journal = files.journal(false);
    let reader = files.pair(&journal);
    let returning_a = reader
        .read_returning_enrollment(&ControlledOriginal, &a, &evidence, |_| Ok(()), false, None)
        .unwrap();
    assert_eq!(returning_a.presentation, presentation);
    assert_eq!(returning_a.active, b_original);
    let recovered_a = reader
        .read_owned_receipt(
            &ControlledOriginal,
            &proof(&owner_a, &a),
            a_child,
            a_root.directory(),
        )
        .unwrap();
    assert_eq!(recovered_a.applicant_id, a_original.applicant_id);
    assert_eq!(
        recovered_a.enrollment_generation,
        a_original.enrollment_generation
    );
    assert_eq!(
        recovered_a.selection_generation,
        a_original.selection_generation
    );
    assert!(
        reader
            .read_owned_receipt(
                &ControlledOriginal,
                &proof(&owner_b, &a),
                a_child,
                a_root.directory()
            )
            .is_err()
    );
    assert!(
        reader
            .read_owned_receipt(
                &ControlledOriginal,
                &proof(&owner_a, &a),
                a_child,
                b_root.directory()
            )
            .is_err()
    );
    drop(journal);

    let journal = files.journal(true);
    let writer = files.pair(&journal);
    let return_to_a = reviewed(43, 51, active(&b_original));
    let selected_a = confirmed(writer.select_applicant(
        &ControlledOriginal,
        &proof(&owner_a, &return_to_a),
        &return_to_a.expected,
        a_child,
        a_root.directory(),
    ));
    assert_eq!(
        selected_a.enrollment_generation,
        a_original.enrollment_generation
    );
    assert_ne!(
        selected_a.selection_generation,
        a_original.selection_generation
    );
    assert_ne!(
        selected_a.selection_generation,
        b_original.selection_generation
    );
    let same_a = reviewed(44, 51, active(&selected_a));
    let kept_a = confirmed(writer.select_applicant(
        &ControlledOriginal,
        &proof(&owner_a, &same_a),
        &same_a.expected,
        a_child,
        a_root.directory(),
    ));
    assert_eq!(
        kept_a.enrollment_generation,
        selected_a.enrollment_generation
    );
    assert_eq!(kept_a.selection_generation, selected_a.selection_generation);
    drop(journal);
    let journal = files.journal(false);
    let returned_a = files
        .pair(&journal)
        .read_returning_enrollment(&ControlledOriginal, &a, &evidence, |_| Ok(()), false, None)
        .unwrap();
    assert_eq!(returned_a.active, selected_a);
    assert_ne!(
        returned_a.active.selection_generation,
        evidence.receipt.selection_generation
    );
}

#[test]
fn a_renumbered_disk_keeps_the_recorded_enrollment_readable() {
    let files = OriginalWorkspace::new();
    let owner = files.control.owner;
    let code = "5b5b5b-5b5b5b";
    let presentation = ApplicantReviewPresentation::from_original(
        Uuid::from_bytes([91; 16]),
        "Original".into(),
        code.into(),
    )
    .unwrap();
    let mut original = reviewed(
        41,
        51,
        ApplicantContext::DistinctNew {
            proof_generation: [11; 16],
        },
    );
    original.intent_digest = presentation
        .original_intent(
            &original,
            files.control.principal,
            &files.control.control_parent,
        )
        .unwrap();
    let journal = files.journal(true);
    let writer = files.pair(&journal);
    confirmed(writer.initialize(&ControlledOriginal));
    let reservation =
        confirmed(writer.reserve_writing_namespace(&ControlledOriginal, &owner, &original));
    let child = reservation.child_id();
    let root = confirmed(writer.create_writing_namespace(
        &ControlledOriginal,
        &files.journal(false),
        reservation,
    ));
    let receipt = confirmed(writer.commit_enrollment(&ControlledOriginal, &root, "Original", code));
    drop(journal);

    let _restarted = crate::recorded_object::renumbered_disk::restart();
    let evidence = |writing_original: ObjectWitness| OriginalEnrollment {
        presentation: presentation.review_id,
        preparation_digest: [0; 32],
        writing_child: child,
        writing_original,
        receipt: receipt.clone(),
    };
    let journal = files.journal(false);
    let read = |reviewed: &ReviewedPreparation, writing: ObjectWitness| {
        files.pair(&journal).read_returning_enrollment(
            &ControlledOriginal,
            reviewed,
            &evidence(writing),
            |_| Ok(()),
            false,
            None,
        )
    };
    let recorded = root.original().clone();
    let returned = read(&original, recorded.clone()).unwrap();
    assert_eq!(returned.active, receipt);
    assert_eq!(returned.presentation, presentation);
    assert_eq!(returned.active_root, recorded);

    let mut other_inode = recorded.clone();
    other_inode.inode += 1;
    assert!(read(&original, other_inode).is_err());
    let mut other_handle = recorded.clone();
    other_handle.handle[0] ^= 1;
    assert!(read(&original, other_handle).is_err());
    let mut changed_intent = original.clone();
    changed_intent.intent_digest[0] ^= 1;
    assert!(read(&changed_intent, recorded.clone()).is_err());

    let writing = files
        .at
        .path()
        .join("workspace")
        .join(format!("applicant-writing-{}", child.simple()));
    fs::rename(&writing, files.at.path().join("held-original")).unwrap();
    fs::DirBuilder::new().mode(0o700).create(&writing).unwrap();
    assert!(read(&original, recorded).is_err(), "a swapped folder");
}

#[test]
fn a_precreated_child_does_not_become_a_writing_root() {
    let files = OriginalWorkspace::new();
    let journal = files.journal(true);
    let writer = files.pair(&journal);
    let a = reviewed(
        41,
        51,
        ApplicantContext::DistinctNew {
            proof_generation: [11; 16],
        },
    );
    let owner = [31; 16];
    confirmed(writer.initialize(&ControlledOriginal));
    let reservation = confirmed(writer.reserve_writing_namespace(&ControlledOriginal, &owner, &a));
    let child_id = reservation.child_id();
    let _preexisting = files.create_reserved_child(child_id);
    assert!(matches!(
        writer.create_writing_namespace(&ControlledOriginal, &files.journal(false), reservation),
        PreparedPairResult::CheckOriginal,
    ));
    assert_eq!(registry_counts(&files), (0, 0, 0));
    assert!(matches!(
        writer.reserve_writing_namespace(&ControlledOriginal, &owner, &a),
        PreparedPairResult::RolledBack
    ));
}

fn registry_counts(files: &OriginalWorkspace) -> (i64, i64, i64) {
    let journal = files.journal(false);
    read_prepared_pair(
        files.pair(&journal).prepared(),
        &ControlledOriginal,
        |rows| {
            rows.query_row(
                "SELECT (SELECT count(*) FROM applicant_bindings), \
                    (SELECT count(*) FROM applicant_selection), \
                    (SELECT count(*) FROM applicant_receipts)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .map_err(PrivateStoreUnavailable::from)
        },
    )
    .unwrap()
}

#[test]
fn enrollment_holds_when_the_durable_writing_child_moves_after_its_creation_returns() {
    let files = OriginalWorkspace::new();
    let journal = files.journal(true);
    let writer = files.pair(&journal);
    let review = reviewed(
        41,
        51,
        ApplicantContext::DistinctNew {
            proof_generation: [11; 16],
        },
    );
    confirmed(writer.initialize(&ControlledOriginal));
    let reservation =
        confirmed(writer.reserve_writing_namespace(&ControlledOriginal, &[31; 16], &review));
    let child_name = writing_child_name(reservation.child_id()).unwrap();
    let created = confirmed(writer.create_writing_namespace(
        &ControlledOriginal,
        &files.journal(false),
        reservation,
    ));
    let root = files.at.path().join("workspace");
    let child = root.join(child_name.to_str().unwrap());
    let displaced = root.join("displaced-original");
    let original = ObjectWitness::original(created.directory(), true).unwrap();
    let original_main = fs::read(root.join("applicant-registry.sqlite3")).unwrap();
    let original_journal = fs::read(root.join("applicant-registry.sqlite3-journal")).unwrap();

    fs::rename(&child, &displaced).unwrap();
    fs::rename(&displaced, &child).unwrap();
    assert_eq!(
        ObjectWitness::original(&File::open(&child).unwrap(), true).unwrap(),
        original
    );
    for _ in 0..2 {
        assert!(matches!(
            writer.commit_enrollment(&ControlledOriginal, &created, "Same", "A"),
            PreparedPairResult::CheckOriginal,
        ));
    }
    assert_eq!(registry_counts(&files), (0, 0, 0));
    assert_eq!(
        fs::read(root.join("applicant-registry.sqlite3")).unwrap(),
        original_main
    );
    assert_eq!(
        fs::read(root.join("applicant-registry.sqlite3-journal")).unwrap(),
        original_journal
    );
}

#[test]
fn a_crossed_journal_refuses_before_creating_the_reserved_directory() {
    let files = OriginalWorkspace::new();
    let other = OriginalWorkspace::new();
    let journal = files.journal(true);
    let writer = files.pair(&journal);
    let a = reviewed(
        41,
        51,
        ApplicantContext::DistinctNew {
            proof_generation: [11; 16],
        },
    );
    confirmed(writer.initialize(&ControlledOriginal));
    let reservation =
        confirmed(writer.reserve_writing_namespace(&ControlledOriginal, &[31; 16], &a));
    let name = writing_child_name(reservation.child_id()).unwrap();
    assert!(matches!(
        writer.create_writing_namespace(&ControlledOriginal, &other.journal(false), reservation),
        PreparedPairResult::CheckOriginal
    ));
    assert!(
        open_child(&files.directory, &name, libc::O_DIRECTORY | libc::O_RDONLY)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
    );
}

#[test]
fn restoring_the_created_directory_name_does_not_restore_creation_custody() {
    let files = OriginalWorkspace::new();
    let child = Uuid::new_v4();
    let name = writing_child_name(child).unwrap();
    let mut continuity = ExpectedDirectoryCreation::observe(&files.directory, &name).unwrap();
    let _original = files.create_reserved_child(child);
    continuity.confirm().unwrap();
    let path = files
        .at
        .path()
        .join("workspace")
        .join(name.to_str().unwrap());
    let temporary = path.with_extension("moved");
    fs::rename(&path, &temporary).unwrap();
    fs::rename(&temporary, &path).unwrap();
    assert!(continuity.confirm().is_err());
    assert!(continuity.confirm().is_err());
}
