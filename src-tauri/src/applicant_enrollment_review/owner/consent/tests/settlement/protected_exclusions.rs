//! Enrollment and the two independent first-use witnesses are real in these cases.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::{
    WritingAccess, exclusion_store as decisions, report_store, with_protected_writing,
};
use private_sqlite::{PreparedPairResult, read_prepared_pair, write_prepared_pair};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

const RECORD: &str = "employer-exclusions.owner";
const SPENT: &str = "employer-exclusions.spent";
const ORIGINALS: &str = "employer-exclusions.requests";
const MAIN: &str = "employer-exclusions.sqlite3";
const JOURNAL: &str = "employer-exclusions.sqlite3-journal";

fn enroll(location: &Path, config: &Path) -> PathBuf {
    let reviews = ApplicantSetupReviews::default();
    let (_, review) = begin_named_window(&reviews, location, config);
    assert!(matches!(
        reviews.confirm_named(config, location, review.review_id),
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    let settled = completed_body(&config.join("applicant-enrollment").join(PUBLISHED)).unwrap();
    let id = Uuid::parse_str(settled["enrollment"]["writing_child"].as_str().unwrap()).unwrap();
    reserved_child(config, location).join(format!("applicant-writing-{}", id.simple()))
}

fn check_unused(location: &Path, config: &Path) -> Result<(Uuid, Uuid), Unconfirmed> {
    with_protected_writing(config, location, WritingAccess::Read, |owner| {
        decisions::with_existing(owner, &|| true, |pair, custody| {
            assert!(pair.is_none());
            let identity = custody.identity();
            assert_ne!(identity.workspace, identity.lineage);
            assert!(!identity.workspace.is_nil() && !identity.lineage.is_nil());
            Ok((identity.workspace, identity.lineage))
        })
    })
}

#[test]
#[ignore = "needs an isolated account"]
fn the_unused_employer_owner_survives_review_without_creating_a_policy() {
    let (location, config) = isolated_application_paths();
    let writing = enroll(&location, &config);
    let account = config.join("applicant-enrollment");
    let file = account.join(RECORD);
    let original = fs::read(&file).unwrap();
    assert_eq!(fs::metadata(&file).unwrap().mode() & 0o7777, 0o600);
    let first = check_unused(&location, &config).unwrap();
    assert_eq!(check_unused(&location, &config).unwrap(), first);
    assert!(
        with_protected_writing(&config, &location, WritingAccess::Write, |owner| {
            decisions::prepare_first_then(owner, &|| false, |_, _| -> Result<(), Unconfirmed> {
                panic!("a retired company review provisioned policy")
            })
        })
        .is_err()
    );
    assert_eq!(fs::read(&file).unwrap(), original);
    for path in [
        account.join(SPENT),
        account.join(ORIGINALS),
        writing.join(MAIN),
        writing.join(JOURNAL),
    ] {
        assert!(!path.exists());
    }
    fs::rename(&file, file.with_extension("before")).unwrap();
    assert!(check_unused(&location, &config).is_err());
    let mut copy = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&file)
        .unwrap();
    std::io::Write::write_all(&mut copy, &original).unwrap();
    drop(copy);
    assert!(check_unused(&location, &config).is_err());
    assert!(!writing.join(MAIN).exists());
    println!(
        "KAREERO_EMPLOYER_STORE_CHECK the_unused_employer_owner_survives_review_without_creating_a_policy"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn the_employer_store_is_separate_and_rejects_replaced_request_history_or_journal() {
    let (location, config) = isolated_application_paths();
    let writing = enroll(&location, &config);
    let account = config.join("applicant-enrollment");
    let report = account.join("prior-application-reports.owner");
    let unchanged = fs::read(&report).unwrap();
    let original = check_unused(&location, &config).unwrap();
    let provision = || {
        with_protected_writing(&config, &location, WritingAccess::Write, |owner| {
            decisions::prepare_first_then(owner, &|| true, |pair, custody| {
                let identity = custody.identity();
                assert_eq!(original, (identity.workspace, identity.lineage));
                let result = write_prepared_pair(pair.write()?, custody, |rows| {
                    rows.execute(
                        "CREATE TABLE storage_control (id INTEGER PRIMARY KEY) STRICT",
                        [],
                    )?;
                    rows.execute("INSERT INTO main.storage_control VALUES (1)", [])?;
                    Ok(())
                });
                assert!(matches!(result, PreparedPairResult::CommittedCandidate(())));
                Ok(())
            })
        })
    };
    provision().unwrap();
    assert!(provision().is_err());
    let read = || {
        with_protected_writing(&config, &location, WritingAccess::Read, |owner| {
            decisions::with_existing(owner, &|| true, |pair, custody| {
                let identity = custody.identity();
                assert_eq!(original, (identity.workspace, identity.lineage));
                let pair = pair.ok_or(Unconfirmed)?;
                assert!(pair.write().is_err());
                read_prepared_pair(pair.read(), custody, |rows| {
                    Ok(
                        rows.query_row("SELECT id FROM main.storage_control", [], |row| {
                            row.get::<_, i64>(0)
                        })?,
                    )
                })
                .map_err(|_| Unconfirmed)
            })
        })
    };
    let paths = [
        account.join(RECORD),
        account.join(SPENT),
        account.join(ORIGINALS),
        writing.join(MAIN),
        writing.join(JOURNAL),
    ];
    let snapshot = || {
        paths.each_ref().map(|path| {
            let info = fs::metadata(path).unwrap();
            assert_eq!(info.mode() & 0o7777, 0o600);
            (
                info.ino(),
                info.mtime(),
                info.mtime_nsec(),
                fs::read(path).unwrap(),
            )
        })
    };
    let before = snapshot();
    assert_eq!(read().unwrap(), 1);
    assert_eq!(before, snapshot());
    for path in [&paths[2], &paths[4]] {
        let moved = path.with_extension("saved");
        fs::rename(path, &moved).unwrap();
        assert!(read().is_err());
        assert!(provision().is_err());
        assert!(!path.exists());
        fs::copy(&moved, path).unwrap();
        assert!(read().is_err());
        fs::remove_file(path).unwrap();
        fs::rename(moved, path).unwrap();
    }
    assert_eq!(fs::read(&report).unwrap(), unchanged);
    with_protected_writing(&config, &location, WritingAccess::Read, |owner| {
        report_store::with_existing(owner, |pair, _| {
            assert!(pair.is_none());
            Ok(())
        })
    })
    .unwrap();
    assert!(!writing.join("prior-application-reports.sqlite3").exists());
    println!(
        "KAREERO_EMPLOYER_STORE_CHECK the_employer_store_is_separate_and_rejects_replaced_request_history_or_journal"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn the_exclusion_owner_requires_its_own_selection_and_only_a_review_reads_the_company() {
    use crate::applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority;
    use crate::saved_goal_entries::{ApplicantAuthority, ApplicantPurpose};

    let (location, config) = isolated_application_paths();
    let writing = enroll(&location, &config);
    let account = config.join("applicant-enrollment");
    let original = fs::read(account.join(RECORD)).unwrap();
    let expected = check_unused(&location, &config).unwrap();
    let authority = FirstApplicantAuthority::new(config.clone());
    let goal = Uuid::new_v4();
    for purpose in [
        ApplicantPurpose::SavedEmployerDecision,
        ApplicantPurpose::EmployerDecisionHistory,
    ] {
        let mut observed = false;
        authority
            .with_purpose_hold(purpose, &location, goal, &mut |held| {
                let selected = held.selection()?;
                assert_eq!(
                    held.company_writing_root().is_some(),
                    purpose == ApplicantPurpose::SavedEmployerDecision
                );
                assert!(held.company_review_owner().is_none());
                assert!(held.assessment_writing_root().is_none());
                assert!(
                    held.with_report_owner(WritingAccess::Read, &mut |_| panic!(
                        "unexpected report grant"
                    ))
                    .is_err()
                );
                // The account lock belongs to this synchronous visit only.
                assert!(check_unused(&location, &config).is_err());
                held.with_exclusion_owner(WritingAccess::Read, &mut |owner| {
                    assert!(owner.current());
                    assert_eq!(owner.receipt.applicant_id, selected.applicant_id);
                    assert_eq!(
                        owner.receipt.enrollment_generation,
                        selected.enrollment_generation
                    );
                    assert_eq!(
                        owner.receipt.selection_generation,
                        selected.selection_generation
                    );
                    decisions::with_existing(owner, &|| true, |pair, custody| {
                        assert!(pair.is_none());
                        let id = custody.identity();
                        assert_eq!((id.workspace, id.lineage), expected);
                        observed = true;
                        Ok(())
                    })
                    .unwrap();
                    Ok(())
                })
            })
            .unwrap();
        assert!(observed);
        assert_eq!(check_unused(&location, &config).unwrap(), expected);
    }
    for purpose in [
        ApplicantPurpose::Capture,
        ApplicantPurpose::CompanyReview,
        ApplicantPurpose::PriorApplicationHistory,
        ApplicantPurpose::OpeningCommit,
    ] {
        authority
            .with_purpose_hold(purpose, &location, goal, &mut |held| {
                assert!(
                    held.with_exclusion_owner(WritingAccess::Write, &mut |_| panic!(
                        "unrelated grant"
                    ))
                    .is_err()
                );
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(fs::read(account.join(RECORD)).unwrap(), original);
    for path in [
        account.join(SPENT),
        account.join(ORIGINALS),
        writing.join(MAIN),
        writing.join(JOURNAL),
    ] {
        assert!(!path.exists());
    }
    println!(
        "KAREERO_EMPLOYER_STORE_CHECK the_exclusion_owner_requires_its_own_selection_and_only_a_review_reads_the_company"
    );
}
