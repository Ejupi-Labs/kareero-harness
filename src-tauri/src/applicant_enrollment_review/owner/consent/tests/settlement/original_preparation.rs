use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::{FirstApplicantAuthority, read_returning},
    applicant_enrollment_commands::EnrollmentReceipt,
    saved_goal_entries::{
        ApplicantAuthority, ApplicantPurpose, ApplicantSelection, SavedGoalFeature,
    },
};
use std::io::Write;

struct OriginalFiles {
    control: PathBuf,
    published: PathBuf,
    registry: PathBuf,
    writing: PathBuf,
}

impl OriginalFiles {
    fn open(config: &Path, location: &Path) -> Self {
        let parent = config.join("applicant-enrollment");
        let registry = reserved_child(config, location);
        let mut writing = fs::read_dir(&registry)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("applicant-writing-")
            });
        let original = writing.next().unwrap();
        assert!(writing.next().is_none());
        Self {
            control: parent.join("applicant-preparation.log"),
            published: parent.join(PUBLISHED),
            registry,
            writing: original,
        }
    }

    fn snapshot(&self, config: &Path, location: &Path) -> impl Eq + std::fmt::Debug {
        (
            original_bytes(config),
            fs::read(&self.published).ok(),
            fs::read(self.registry.join("applicant-registry.sqlite3")).unwrap(),
            fs::read(self.registry.join("applicant-registry.sqlite3-journal")).unwrap(),
            ObjectWitness::original(&File::open(&self.writing).unwrap(), true).unwrap(),
            fs::read_dir(&self.writing).unwrap().count(),
            fs::read_dir(&self.registry).unwrap().count(),
            fs::read_dir(self.control.parent().unwrap())
                .unwrap()
                .count(),
            fs::read(location.join("old-saved-item")).unwrap(),
        )
    }

    fn write_control(&self, bytes: &[u8]) {
        let witness = ObjectWitness::original(&File::open(&self.control).unwrap(), false).unwrap();
        let mut file = File::options().write(true).open(&self.control).unwrap();
        assert_eq!(
            unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            0
        );
        file.set_len(0).unwrap();
        file.write_all(bytes).unwrap();
        file.sync_all().unwrap();
        assert_eq!(ObjectWitness::original(&file, false).unwrap(), witness);
    }

    fn lock_free(&self, config: &Path) -> (File, File) {
        let account = File::open(config).unwrap();
        let preparation = File::open(&self.control).unwrap();
        for file in [&account, &preparation] {
            assert_eq!(
                unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
                0
            );
        }
        (account, preparation)
    }
}

fn reencoded_original(prefix: &[u8]) -> Vec<u8> {
    let size = u32::from_le_bytes(prefix[..4].try_into().unwrap()) as usize;
    let mut payload = vec![b' '];
    payload.extend(&prefix[36..36 + size]);
    let mut changed = (payload.len() as u32).to_le_bytes().to_vec();
    changed.extend(Sha256::digest(&payload));
    changed.extend(&payload);
    changed.extend(&prefix[36 + size..]);
    assert_ne!(changed, prefix);
    changed
}

fn assert_independent_readers(
    config: &Path,
    location: &Path,
    expected: Option<&EnrollmentReceipt>,
) {
    let native = FirstApplicantAuthority::new(config.to_owned());
    assert!(native.permits(ApplicantPurpose::Capture));
    assert!(native.permits(ApplicantPurpose::Feature(
        SavedGoalFeature::VerifiedOpenings
    )));
    assert!(native.permits(ApplicantPurpose::Feature(
        SavedGoalFeature::FollowedCompanies
    )));
    assert!(!native.permits(ApplicantPurpose::AssessmentHistory));
    assert!(native.permits(ApplicantPurpose::PriorApplicationHistory));
    let returning = ApplicantSetupReviews::default();
    if let Some(receipt) = expected {
        assert_eq!(
            read_returning(config, location, |snapshot| snapshot.original).unwrap(),
            *receipt
        );
        let (_, choice, _) = fresh_choice(&returning, config, location);
        assert!(matches!(
            returning.returning(config, location, NamedCheckTarget::CheckReturn { choice }),
            NamedEnrollmentResult::Returned { current: true, .. }
        ));
        let selection = ApplicantSelection {
            applicant_id: receipt.applicant_id,
            enrollment_generation: receipt.enrollment_generation,
            selection_generation: receipt.selection_generation,
        };
        native
            .with_hold(location, Uuid::new_v4(), &mut |held| {
                assert_eq!(held.selection()?, selection);
                Ok(())
            })
            .unwrap();
    } else {
        assert!(
            read_returning(config, location, |_| panic!(
                "unproved original reached return"
            ))
            .is_err()
        );
        assert!(matches!(
            returning.returning(config, location, NamedCheckTarget::ReturnEligibility {}),
            NamedEnrollmentResult::Held
        ));
        assert!(
            native
                .with_hold(location, Uuid::new_v4(), &mut |_| panic!(
                    "unproved original reached public reader"
                ))
                .is_err()
        );
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn exact_preparation_bytes_are_required_for_the_original_warm_and_cold_receipt() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = reviews.confirm_named(&config, &location, original.review_id)
    else {
        panic!("independent original enrollment required");
    };
    let files = OriginalFiles::open(&config, &location);
    let prefix = fs::read(&files.control).unwrap();
    let original_events_before = original_events(&config);
    assert_eq!(original_events_before.len(), 8);
    let healthy_bytes = files.snapshot(&config, &location);
    let healthy = || {
        assert!(
            matches!(reviews.check_named(&config, &location, original.review_id),
            NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: true, .. } if same == receipt)
        );
        assert_independent_readers(&config, &location, Some(&receipt));
        assert_eq!(files.snapshot(&config, &location), healthy_bytes);
    };
    healthy();

    let size = u32::from_le_bytes(prefix[..4].try_into().unwrap()) as usize;
    let mut ninth = prefix.clone();
    ninth.extend(&prefix[..36 + size]);
    let mut malformed_header = prefix.clone();
    malformed_header[0] ^= 1;
    let mut malformed_digest = prefix.clone();
    malformed_digest[4] ^= 1;
    let mut extended = prefix.clone();
    extended.extend(b"unsupported additional preparation bytes");
    let changed = reencoded_original(&prefix);
    files.write_control(&changed);
    assert_eq!(original_events(&config), original_events_before);
    assert_ne!(Sha256::digest(&changed), Sha256::digest(&prefix));
    let held = |bytes: &[u8]| {
        files.write_control(bytes);
        let before = files.snapshot(&config, &location);
        assert_independent_readers(&config, &location, None);
        let warm = reviews.check_named(&config, &location, original.review_id);
        assert_eq!(files.snapshot(&config, &location), before);
        assert!(matches!(warm, NamedEnrollmentResult::Pending { .. }));
    };
    for variant in [
        &ninth,
        &malformed_header,
        &malformed_digest,
        &extended,
        &changed,
    ] {
        held(variant);
    }
    files.write_control(&prefix);
    healthy();

    let displaced = files.published.with_file_name("held-original-publication");
    fs::rename(&files.published, &displaced).unwrap();
    let publication = fs::read(&displaced).unwrap();
    let absent = files.snapshot(&config, &location);
    assert!(
        matches!(reviews.check_named(&config, &location, original.review_id),
        NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: false, .. } if same == receipt)
    );
    assert_independent_readers(&config, &location, None);
    assert_eq!(files.snapshot(&config, &location), absent);
    held(&changed);
    assert_eq!(fs::read(&displaced).unwrap(), publication);
    files.write_control(&prefix);
    fs::rename(&displaced, &files.published).unwrap();
    healthy();
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

#[test]
#[ignore = "needs an isolated account"]
fn an_original_digest_change_during_warm_reply_withholds_the_receipt() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = reviews.confirm_named(&config, &location, original.review_id)
    else {
        panic!("independent original enrollment required");
    };
    let files = OriginalFiles::open(&config, &location);
    let prefix = fs::read(&files.control).unwrap();
    let changed = reencoded_original(&prefix);
    let healthy_bytes = files.snapshot(&config, &location);
    let edited = reviews.check_named_observed(&config, &location, original.review_id, || {
        files.write_control(&changed);
    });
    assert_eq!(fs::read(&files.control).unwrap(), changed);
    let after = files.snapshot(&config, &location);
    let changed_read = reviews.check_named(&config, &location, original.review_id);
    assert_independent_readers(&config, &location, None);
    assert_eq!(files.snapshot(&config, &location), after);
    files.write_control(&prefix);
    let restored = reviews.check_named_observed(&config, &location, original.review_id, || {
        files.write_control(&changed);
        files.write_control(&prefix);
    });
    assert_eq!(files.snapshot(&config, &location), healthy_bytes);
    assert!(
        matches!(reviews.check_named(&config, &location, original.review_id),
        NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: true, .. } if same == receipt)
    );
    assert_independent_readers(&config, &location, Some(&receipt));
    assert_eq!(files.snapshot(&config, &location), healthy_bytes);
    assert!(matches!(edited, NamedEnrollmentResult::Pending { .. }));
    assert!(matches!(
        changed_read,
        NamedEnrollmentResult::Pending { .. }
    ));
    assert!(matches!(restored, NamedEnrollmentResult::Pending { .. }));
}

#[test]
#[ignore = "needs an isolated account"]
fn an_original_settlement_change_during_warm_reply_withholds_the_receipt() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = reviews.confirm_named(&config, &location, original.review_id)
    else {
        panic!("independent original enrollment required");
    };
    let files = OriginalFiles::open(&config, &location);
    let displaced = files.published.with_file_name("held-delayed-settlement");
    let publication = fs::read(&files.published).unwrap();
    let witness = ObjectWitness::original(&File::open(&files.published).unwrap(), false).unwrap();
    let before = files.snapshot(&config, &location);
    let healthy = || {
        assert!(
            matches!(reviews.check_named(&config, &location, original.review_id),
            NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: true, .. } if same == receipt)
        );
        assert_eq!(files.snapshot(&config, &location), before);
    };
    healthy();
    let moved = reviews.check_named_observed(&config, &location, original.review_id, || {
        let _free = files.lock_free(&config);
        fs::rename(&files.published, &displaced).unwrap();
        fs::rename(&displaced, &files.published).unwrap();
    });
    healthy();
    let edited = reviews.check_named_observed(&config, &location, original.review_id, || {
        let _free = files.lock_free(&config);
        let mut altered = publication.clone();
        altered[0] ^= 1;
        fs::write(&files.published, altered).unwrap();
        fs::write(&files.published, &publication).unwrap();
        assert_eq!(
            ObjectWitness::original(&File::open(&files.published).unwrap(), false).unwrap(),
            witness
        );
    });
    healthy();
    fs::rename(&files.published, &displaced).unwrap();
    let absent = files.snapshot(&config, &location);
    assert!(
        matches!(reviews.check_named_observed(&config, &location, original.review_id, || {
        let _free = files.lock_free(&config);
    }), NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: false, .. } if same == receipt)
    );
    assert_independent_readers(&config, &location, None);
    assert_eq!(files.snapshot(&config, &location), absent);
    assert_eq!(fs::read(&displaced).unwrap(), publication);
    fs::rename(&displaced, &files.published).unwrap();
    healthy();
    assert!(matches!(moved, NamedEnrollmentResult::Pending { .. }));
    assert!(matches!(edited, NamedEnrollmentResult::Pending { .. }));
}

#[test]
#[ignore = "needs an isolated account"]
fn failed_publication_keeps_only_the_intact_verified_warm_original() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    let occupied = config.join("applicant-enrollment").join(PUBLISHED);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: false,
        ..
    } = reviews.confirm_named_observed(&config, &location, original.review_id, |cut| {
        if cut == Cut::BeforeSettlementStaging {
            fs::write(&occupied, b"synthetic occupied settlement leaf").unwrap();
        }
    })
    else {
        panic!("closed original required even when publication fails");
    };
    let files = OriginalFiles::open(&config, &location);
    let prefix = fs::read(&files.control).unwrap();
    let before = files.snapshot(&config, &location);
    let healthy = || {
        assert!(
            matches!(reviews.check_named(&config, &location, original.review_id),
            NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: false, .. } if same == receipt)
        );
        assert_independent_readers(&config, &location, None);
        assert_eq!(files.snapshot(&config, &location), before);
    };
    healthy();
    files.write_control(&reencoded_original(&prefix));
    let changed = files.snapshot(&config, &location);
    assert_independent_readers(&config, &location, None);
    let warm = reviews.check_named(&config, &location, original.review_id);
    assert_eq!(files.snapshot(&config, &location), changed);
    files.write_control(&prefix);
    healthy();
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    assert!(matches!(warm, NamedEnrollmentResult::Pending { .. }));
}

fn write_late_leaf(path: &Path) {
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = File::options()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)
        .unwrap();
    file.write_all(b"synthetic late leaf").unwrap();
    file.sync_all().unwrap();
}

fn compare_late_required_absence(
    leaf: impl FnOnce(&OriginalFiles) -> PathBuf,
    permits_warm_without_restart: bool,
) {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = reviews.confirm_named(&config, &location, original.review_id)
    else {
        panic!("independent original enrollment required");
    };
    let files = OriginalFiles::open(&config, &location);
    let leaf = leaf(&files);
    let before = files.snapshot(&config, &location);
    let healthy = || {
        assert!(
            matches!(reviews.check_named(&config, &location, original.review_id),
            NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: true, .. } if same == receipt)
        );
        assert_independent_readers(&config, &location, Some(&receipt));
        assert_eq!(files.snapshot(&config, &location), before);
    };
    healthy();
    let late = reviews.check_named_observed(&config, &location, original.review_id, || {
        let _free = files.lock_free(&config);
        write_late_leaf(&leaf);
    });
    assert_eq!(fs::read(&leaf).unwrap(), b"synthetic late leaf");
    let occupied = files.snapshot(&config, &location);
    let fresh = reviews.check_named(&config, &location, original.review_id);
    if permits_warm_without_restart {
        assert!(
            matches!(fresh, NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: false, .. } if same == receipt)
        );
    } else {
        assert!(matches!(fresh, NamedEnrollmentResult::Pending { .. }));
    }
    assert_independent_readers(&config, &location, None);
    assert_eq!(files.snapshot(&config, &location), occupied);
    assert_eq!(fs::read(&leaf).unwrap(), b"synthetic late leaf");
    fs::remove_file(&leaf).unwrap();
    healthy();

    let transient = reviews.check_named_observed(&config, &location, original.review_id, || {
        let _free = files.lock_free(&config);
        write_late_leaf(&leaf);
        fs::remove_file(&leaf).unwrap();
    });
    assert_eq!(files.snapshot(&config, &location), before);
    healthy();
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    assert!(
        matches!(late, NamedEnrollmentResult::Pending { .. }),
        "late presence of {leaf:?}"
    );
    assert!(
        matches!(transient, NamedEnrollmentResult::Pending { .. }),
        "transient presence of {leaf:?}"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn a_late_settlement_staging_name_withholds_the_verified_warm_reply() {
    compare_late_required_absence(|files| files.published.with_file_name(STAGED), true);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_late_original_publication_pending_name_withholds_the_warm_reply() {
    compare_late_required_absence(
        |files| files.control.with_file_name("original.pending"),
        false,
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn a_late_registry_wal_name_withholds_the_warm_reply() {
    compare_late_required_absence(
        |files| files.registry.join("applicant-registry.sqlite3-wal"),
        false,
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn a_late_registry_shm_name_withholds_the_warm_reply() {
    compare_late_required_absence(
        |files| files.registry.join("applicant-registry.sqlite3-shm"),
        false,
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn unrelated_sibling_changes_preserve_the_verified_warm_reply() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = reviews.confirm_named(&config, &location, original.review_id)
    else {
        panic!("independent original enrollment required");
    };
    let files = OriginalFiles::open(&config, &location);
    let before = files.snapshot(&config, &location);
    for parent in [files.control.parent().unwrap(), &files.registry] {
        let unrelated = parent.join("synthetic-unrelated-sibling");
        let late = reviews.check_named_observed(&config, &location, original.review_id, || {
            let _free = files.lock_free(&config);
            write_late_leaf(&unrelated);
        });
        assert!(
            matches!(late, NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: true, .. } if same == receipt)
        );
        assert_eq!(fs::read(&unrelated).unwrap(), b"synthetic late leaf");
        let occupied = files.snapshot(&config, &location);
        assert_independent_readers(&config, &location, Some(&receipt));
        assert_eq!(files.snapshot(&config, &location), occupied);
        fs::remove_file(&unrelated).unwrap();
        let transient =
            reviews.check_named_observed(&config, &location, original.review_id, || {
                let _free = files.lock_free(&config);
                write_late_leaf(&unrelated);
                fs::remove_file(&unrelated).unwrap();
            });
        assert!(
            matches!(transient, NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: true, .. } if same == receipt)
        );
        assert_eq!(files.snapshot(&config, &location), before);
    }
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

fn confirmed_receipt(config: &Path, location: &Path) -> EnrollmentReceipt {
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, location, config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = reviews.confirm_named(config, location, original.review_id)
    else {
        panic!("independent original enrollment required");
    };
    receipt
}

fn first_selection(receipt: &EnrollmentReceipt) -> ApplicantSelection {
    ApplicantSelection {
        applicant_id: receipt.applicant_id,
        enrollment_generation: receipt.enrollment_generation,
        selection_generation: receipt.selection_generation,
    }
}

fn assert_synchronous_fence(config: &Path, preparation: &Path) {
    for path in [config, preparation] {
        let file = File::open(path).unwrap();
        assert_eq!(
            unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            -1
        );
        assert_eq!(
            std::io::Error::last_os_error().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

/// The attempt must compute under genuine original custody, invoke the change at its
/// pause, and report whether it withheld the computed result. Use fresh admission each time.
fn compare_delayed_names(
    files: &OriginalFiles,
    config: &Path,
    location: &Path,
    mut attempt: impl FnMut(&mut dyn FnMut()) -> bool,
) {
    let cases = [
        (files.control.with_file_name("original.pending"), true),
        (files.published.with_file_name(STAGED), true),
        (files.registry.join("applicant-registry.sqlite3-wal"), true),
        (files.registry.join("applicant-registry.sqlite3-shm"), true),
        (
            files.control.with_file_name("synthetic-unrelated-sibling"),
            false,
        ),
        (files.registry.join("synthetic-unrelated-sibling"), false),
    ];
    let baseline = files.snapshot(config, location);
    let mut observations = Vec::new();
    for (leaf, should_withhold) in cases {
        for transient in [false, true] {
            let mut changed = false;
            let withheld = attempt(&mut || {
                assert!(!changed);
                changed = true;
                write_late_leaf(&leaf);
                if transient {
                    fs::remove_file(&leaf).unwrap();
                }
            });
            assert!(
                changed,
                "the already admitted operation must reach its pause"
            );
            if transient {
                assert!(!leaf.exists());
            } else {
                assert_eq!(fs::read(&leaf).unwrap(), b"synthetic late leaf");
                fs::remove_file(&leaf).unwrap();
            }
            assert!(
                files.snapshot(config, location) == baseline,
                "original state changed"
            );
            assert!(
                !attempt(&mut || {}),
                "fresh restored admission must succeed"
            );
            assert!(
                files.snapshot(config, location) == baseline,
                "restored state changed"
            );
            let name = leaf.file_name().unwrap().to_string_lossy().into_owned();
            let directory = if leaf.parent() == Some(files.registry.as_path()) {
                "registry"
            } else {
                "control"
            };
            println!("{name} in {directory}: transient={transient}, withheld={withheld}");
            observations.push((directory, name, transient, withheld, should_withhold));
        }
    }
    assert_eq!(observations.len(), 12);
    let distinct = observations
        .iter()
        .map(|(directory, name, transient, _, _)| (*directory, name.as_str(), *transient))
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(distinct.len(), 12);
    let refused = observations
        .iter()
        .filter(|(_, _, _, withheld, _)| *withheld)
        .count();
    assert_eq!(refused, 8);
    assert_eq!(observations.len() - refused, 4);
    assert_eq!(original_settlement_counts(config, location), [1, 1, 1, 1]);
    assert!(
        observations
            .iter()
            .all(|(_, _, _, withheld, expected)| withheld == expected),
        "{observations:?}"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn conflicting_names_withhold_the_cold_original_projection() {
    let (location, config) = isolated_application_paths();
    let receipt = confirmed_receipt(&config, &location);
    let files = OriginalFiles::open(&config, &location);
    compare_delayed_names(&files, &config, &location, |change| {
        let mut visited = false;
        let result = read_returning(&config, &location, |snapshot| {
            assert_eq!(snapshot.original, receipt);
            assert_eq!(snapshot.active, receipt);
            assert_synchronous_fence(&config, &files.control);
            visited = true;
            change();
            snapshot.original
        });
        assert!(visited);
        if let Ok(ref returned) = result {
            assert_eq!(returned, &receipt);
        }
        result.is_err()
    });
}

#[test]
#[ignore = "needs an isolated account"]
fn conflicting_names_withhold_the_active_original_selection() {
    let (location, config) = isolated_application_paths();
    let receipt = confirmed_receipt(&config, &location);
    let files = OriginalFiles::open(&config, &location);
    let native = FirstApplicantAuthority::new(config.clone());
    let expected = first_selection(&receipt);
    compare_delayed_names(&files, &config, &location, |change| {
        let mut withheld_inside = None;
        let result = native.with_hold(&location, Uuid::new_v4(), &mut |held| {
            assert_eq!(held.selection()?, expected);
            assert_synchronous_fence(&config, &files.control);
            change();
            withheld_inside = Some(held.selection().is_err());
            Ok(())
        });
        assert_eq!(withheld_inside, Some(result.is_err()));
        result.is_err()
    });
}

#[test]
#[ignore = "needs an isolated account"]
fn conflicting_names_withhold_the_pending_verified_opening_reply() {
    use crate::saved_goal_entries::with_first_public_reply_fixture;
    let (location, config) = isolated_application_paths();
    let old_item = location.join("old-saved-item");
    assert!(fs::read(&old_item).unwrap() == b"synthetic existing saved item");
    let receipt = confirmed_receipt(&config, &location);
    let files = OriginalFiles::open(&config, &location);
    let native = FirstApplicantAuthority::new(config.clone());
    with_first_public_reply_fixture(&location, &native, first_selection(&receipt), |attempt| {
        compare_delayed_names(&files, &config, &location, |change| {
            attempt(&mut || {
                let _free = files.lock_free(&config);
                change();
            })
        });
    });
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    assert!(fs::read(&old_item).unwrap() == b"synthetic existing saved item");
    eprintln!("KAREERO_ACCOUNT_CHECK late-names refused=8 unrelated=4 originals=4");
}
