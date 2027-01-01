//! The ordinary first applicant owns a separately evidenced report namespace.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::anchor::{
    FirstApplicantAuthority, WritingAccess, report_store,
    route_checks::{self, Between},
    with_protected_writing,
};
use crate::saved_goal_entries::{ApplicantAuthority, ApplicantPurpose};
use std::os::{fd::AsRawFd, unix::fs::MetadataExt};

const RECORD: &str = "prior-application-reports.owner";
const SPENT: &str = "prior-application-reports.spent";
const MAIN: &str = "prior-application-reports.sqlite3";
const JOURNAL: &str = "prior-application-reports.sqlite3-journal";

fn confirmed(location: &Path, config: &Path) -> PathBuf {
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, location, config);
    assert!(matches!(
        reviews.confirm_named(config, location, original.review_id),
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    settled_writing(location, config)
}

fn settled_writing(location: &Path, config: &Path) -> PathBuf {
    let settled = completed_body(&config.join("applicant-enrollment").join(PUBLISHED)).unwrap();
    let id = Uuid::parse_str(settled["enrollment"]["writing_child"].as_str().unwrap()).unwrap();
    reserved_child(config, location).join(format!("applicant-writing-{}", id.simple()))
}

fn assert_unused_report_storage(location: &Path, config: &Path, writing: &Path) {
    let record = config.join("applicant-enrollment").join(RECORD);
    let bytes = fs::read(&record).unwrap();
    assert!(!bytes.is_empty());
    assert_eq!(fs::metadata(&record).unwrap().mode() & 0o7777, 0o600);
    assert!(!writing.join(MAIN).exists());
    assert!(!writing.join(JOURNAL).exists());
    with_protected_writing(config, location, WritingAccess::Read, |owner| {
        report_store::with_existing(owner, |pair, namespace| {
            use crate::prior_application_history::ReportWritingNamespace;
            assert!(pair.is_none());
            let profile = namespace.original_profile().metadata().unwrap();
            let allocated = namespace.original_workspace().metadata().unwrap();
            assert_ne!(
                (profile.dev(), profile.ino()),
                (allocated.dev(), allocated.ino())
            );
            Ok(())
        })
    })
    .unwrap();
    assert_eq!(fs::read(&record).unwrap(), bytes);
    assert!(!writing.join(MAIN).exists());
    assert!(!writing.join(JOURNAL).exists());
}

#[test]
fn fresh_confirmation_proves_unused_report_storage_without_initializing_it() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    let writing = confirmed(&location, &config);
    assert_unused_report_storage(&location, &config, &writing);
    println!(
        "\nKAREERO_REPORT_STORAGE_CHECK fresh_confirmation_proves_unused_report_storage_without_initializing_it"
    );
}

#[test]
fn report_purpose_lends_only_its_original_writing_owner_and_never_assessment_access() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    let _writing = confirmed(&location, &config);
    let authority = FirstApplicantAuthority::new(config.clone());
    let goal = Uuid::new_v4();
    authority
        .with_purpose_hold(
            ApplicantPurpose::PriorApplicationHistory,
            &location,
            goal,
            &mut |held| {
                assert!(held.assessment_writing_root().is_none());
                held.with_report_owner(WritingAccess::Read, &mut |owner| {
                    assert!(owner.current());
                    Ok(())
                })
            },
        )
        .unwrap();
    authority
        .with_purpose_hold(ApplicantPurpose::Capture, &location, goal, &mut |held| {
            assert!(
                held.with_report_owner(WritingAccess::Read, &mut |_| {
                    panic!("Capture lent report storage")
                })
                .is_err()
            );
            Ok(())
        })
        .unwrap();
    println!(
        "\nKAREERO_REPORT_STORAGE_CHECK report_purpose_lends_only_its_original_writing_owner_and_never_assessment_access"
    );
}

#[test]
fn a_lost_or_replaced_unused_witness_cannot_be_rebuilt_by_open_or_save() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    let writing = confirmed(&location, &config);
    let record = config.join("applicant-enrollment").join(RECORD);
    let original = fs::read(&record).unwrap();
    fs::rename(&record, record.with_extension("moved")).unwrap();
    let read = || {
        with_protected_writing(&config, &location, WritingAccess::Read, |owner| {
            report_store::with_existing(owner, |_, _| -> Result<(), Unconfirmed> {
                panic!("lost receipt authorized storage")
            })
        })
    };
    let save = || {
        with_protected_writing(
            &config,
            &location,
            WritingAccess::Write,
            report_store::prepare_first,
        )
    };
    assert!(read().is_err());
    assert!(save().is_err());
    assert!(!record.exists());
    use std::os::unix::fs::OpenOptionsExt;
    let mut substitute = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&record)
        .unwrap();
    std::io::Write::write_all(&mut substitute, &original).unwrap();
    drop(substitute);
    assert!(read().is_err());
    assert!(save().is_err());
    assert!(!writing.join(MAIN).exists());
    assert!(!writing.join(JOURNAL).exists());
    println!(
        "\nKAREERO_REPORT_STORAGE_CHECK a_lost_or_replaced_unused_witness_cannot_be_rebuilt_by_open_or_save"
    );
}

#[test]
fn deliberate_first_use_commits_the_two_original_names_and_never_recreates_a_missing_file() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    let writing = confirmed(&location, &config);
    let record = config.join("applicant-enrollment").join(RECORD);
    let unused = fs::read(&record).unwrap();
    let assert_journal_access = |pair: private_sqlite::PreparedPair<'_>, access: i32| {
        let flags = unsafe { libc::fcntl(pair.journal.as_raw_fd(), libc::F_GETFL) };
        assert!(flags >= 0);
        assert_eq!(flags & libc::O_ACCMODE, access);
        assert_eq!(
            flags & (libc::O_NONBLOCK | libc::O_PATH | libc::O_APPEND | libc::O_DIRECT),
            0
        );
    };
    let prepare = || {
        with_protected_writing(&config, &location, WritingAccess::Write, |owner| {
            report_store::prepare_first_then(owner, &|| true, |pair, _| {
                assert_journal_access(pair.read(), libc::O_RDONLY);
                assert_journal_access(pair.write()?, libc::O_RDWR);
                Ok(())
            })
        })
    };
    prepare().unwrap();
    let main = writing.join(MAIN);
    let journal = writing.join(JOURNAL);
    let original_main = fs::metadata(&main).unwrap();
    let original_journal = fs::metadata(&journal).unwrap();
    assert_ne!(original_main.ino(), original_journal.ino());
    let complete = fs::read(&record).unwrap();
    assert!(complete.starts_with(&unused) && complete.len() > unused.len());
    assert!(prepare().is_err());
    with_protected_writing(&config, &location, WritingAccess::Read, |owner| {
        report_store::with_existing(owner, |pair, _| {
            let pair = pair.expect("original completed report pair");
            assert_journal_access(pair.read(), libc::O_RDONLY);
            assert!(pair.write().is_err());
            Ok(())
        })
    })
    .unwrap();
    fs::rename(&journal, journal.with_extension("moved")).unwrap();
    assert!(
        with_protected_writing(&config, &location, WritingAccess::Read, |owner| {
            report_store::with_existing(owner, |_, _| -> Result<(), Unconfirmed> {
                panic!("lost journal authorized storage")
            })
        })
        .is_err()
    );
    assert!(prepare().is_err());
    assert!(!journal.exists());
    assert_eq!(fs::metadata(&main).unwrap().ino(), original_main.ino());
    assert_eq!(fs::read(&record).unwrap(), complete);
    use std::os::unix::fs::OpenOptionsExt;
    let substitute = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&journal)
        .unwrap();
    assert_ne!(substitute.metadata().unwrap().ino(), original_journal.ino());
    drop(substitute);
    for access in [WritingAccess::Read, WritingAccess::Write] {
        assert!(
            with_protected_writing(&config, &location, access, |owner| {
                report_store::with_existing(owner, |_, _| -> Result<(), Unconfirmed> {
                    panic!("replacement journal authorized storage")
                })
            })
            .is_err()
        );
    }
    assert!(prepare().is_err());
    assert_eq!(fs::metadata(&main).unwrap().ino(), original_main.ino());
    assert_eq!(fs::read(&record).unwrap(), complete);
    println!(
        "\nKAREERO_REPORT_STORAGE_CHECK deliberate_first_use_commits_the_two_original_names_and_never_recreates_a_missing_file"
    );
}

#[test]
fn a_consumed_unused_witness_cannot_return_to_first_use_after_its_prefix_is_restored() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    let writing = confirmed(&location, &config);
    let record = config.join("applicant-enrollment").join(RECORD);
    let spent = config
        .join("applicant-enrollment")
        .join("prior-application-reports.spent");
    let unused = fs::read(&record).unwrap();
    assert!(!spent.exists());
    let prepare = || {
        with_protected_writing(
            &config,
            &location,
            WritingAccess::Write,
            report_store::prepare_first,
        )
    };
    prepare().unwrap();
    let completed = fs::read(&record).unwrap();
    let consumed = fs::read(&spent).unwrap();
    // Losing the spent marker alone cannot make the otherwise complete pair usable.
    fs::rename(&spent, spent.with_extension("moved")).unwrap();
    let read = || {
        with_protected_writing(&config, &location, WritingAccess::Read, |owner| {
            report_store::with_existing(owner, |_, _| -> Result<(), Unconfirmed> {
                panic!("lost consumption authorized storage")
            })
        })
    };
    assert!(read().is_err());
    assert!(prepare().is_err());
    fs::rename(spent.with_extension("moved"), &spent).unwrap();
    assert_eq!(fs::read(&record).unwrap(), completed);
    // Returning the original witness inode to its unused bytes while both
    // named SQLite objects are gone is still a consumed first-use state.
    fs::remove_file(writing.join(MAIN)).unwrap();
    fs::remove_file(writing.join(JOURNAL)).unwrap();
    fs::write(&record, &unused).unwrap();
    assert!(read().is_err());
    assert!(prepare().is_err());
    assert!(!writing.join(MAIN).exists());
    assert!(!writing.join(JOURNAL).exists());
    assert_eq!(fs::read(&spent).unwrap(), consumed);
    // The person's own action is the one named exception: a real stop leaves
    // this state too, and with both files absent nothing is overwritten. It
    // gives back no report, and saving alone keeps refusing.
    with_protected_writing(&config, &location, WritingAccess::Write, |owner| {
        report_store::complete_first_then(owner, &|| true, |_, _| Ok(()))
    })
    .unwrap();
    assert_eq!(fs::metadata(writing.join(MAIN)).unwrap().len(), 0);
    assert_eq!(fs::metadata(writing.join(JOURNAL)).unwrap().len(), 0);
    assert_eq!(fs::read(&spent).unwrap(), consumed);
    assert!(prepare().is_err());
    println!(
        "\nKAREERO_REPORT_STORAGE_CHECK a_consumed_unused_witness_cannot_return_to_first_use_after_its_prefix_is_restored"
    );
}

#[test]
fn lost_original_posting_during_first_use_holds_before_any_report_file_can_be_created() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    let writing = confirmed(&location, &config);
    let record = config.join("applicant-enrollment").join(RECORD);
    let spent = config
        .join("applicant-enrollment")
        .join("prior-application-reports.spent");
    let unused = fs::read(&record).unwrap();
    let run = |current: &dyn Fn() -> bool| {
        with_protected_writing(&config, &location, WritingAccess::Write, |owner| {
            report_store::prepare_first_then(owner, &current, |_, _| -> Result<(), Unconfirmed> {
                panic!("lost original posting reached the report pair")
            })
        })
    };
    assert!(run(&|| false).is_err());
    assert!(!spent.exists());
    assert_eq!(fs::read(&record).unwrap(), unused);
    // Lose the held posting at the first independent physical effect.
    assert!(run(&|| !spent.exists()).is_err());
    assert!(spent.exists());
    assert!(!writing.join(MAIN).exists());
    assert!(!writing.join(JOURNAL).exists());
    assert!(
        with_protected_writing(&config, &location, WritingAccess::Read, |owner| {
            report_store::with_existing(owner, |_, _| -> Result<(), Unconfirmed> {
                panic!("disputed first use supplied a positive read")
            })
        })
        .is_err()
    );
    println!(
        "\nKAREERO_REPORT_STORAGE_CHECK lost_original_posting_during_first_use_holds_before_any_report_file_can_be_created"
    );
}

/// Whether one answer refuses a change made at `between`. The answer before the
/// change is positive, and the whole visit then also withholds its value.
fn refuses_a_change_within_one_answer(
    (location, config): (&Path, &Path),
    access: WritingAccess,
    between: route_checks::Between,
    [live, decision]: [&dyn Fn() -> bool; 2],
    change: impl FnOnce() + 'static,
) -> bool {
    use crate::prior_application_history::ReportWritingNamespace;
    use private_sqlite::PreparedPairUse::OriginalObjects;
    use std::{cell::Cell, rc::Rc};
    let refused = Cell::new(false);
    let released = with_protected_writing(config, location, access, |owner| {
        report_store::with_existing_scoped(owner, &live, |_, custody| {
            let current = || custody.originals_current_with(OriginalObjects, decision);
            assert!(current());
            let completed = Rc::new(Cell::new(false));
            let done = Rc::clone(&completed);
            route_checks::change_at(between, move || {
                change();
                done.set(true);
            });
            refused.set(!current());
            assert!(completed.get(), "the answer never reached this change");
            Ok(())
        })
    });
    // Only the caller knows its own decision, so the visit cannot withhold it.
    refused.get() && (released.is_err() || !decision())
}

#[test]
fn a_change_between_two_checks_of_one_answer_is_refused_in_that_answer() {
    use std::{cell::Cell, io::Write, rc::Rc};
    type ChangedOriginal = (PathBuf, fn(&Path));
    // The object is back under its name at once, so only a watch can tell.
    fn move_away_and_back(original: &Path) {
        let away = original.with_extension("away");
        fs::rename(original, &away).unwrap();
        fs::rename(away, original).unwrap();
    }
    // The object and its name stay the same.
    fn add_one_byte(original: &Path) {
        let mut file = fs::OpenOptions::new().append(true).open(original).unwrap();
        file.write_all(b" ").unwrap();
    }
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    let writing = confirmed(&location, &config);
    with_protected_writing(
        &config,
        &location,
        WritingAccess::Write,
        report_store::prepare_first,
    )
    .unwrap();
    let control = config.join("applicant-enrollment");
    let enrollment = control.join("applicant-preparation.log");
    let changes: [ChangedOriginal; 7] = [
        (control.join(RECORD), move_away_and_back),
        (control.join(RECORD), add_one_byte),
        (control.join(SPENT), move_away_and_back),
        (writing.join(MAIN), add_one_byte),
        (writing.join(JOURNAL), move_away_and_back),
        (enrollment.clone(), move_away_and_back),
        (enrollment, add_one_byte),
    ];
    let account = (location.as_path(), config.as_path());
    for between in [Between::RouteAndOwnFacts, Between::OwnFactsAndRoute] {
        for access in [WritingAccess::Read, WritingAccess::Write] {
            for (path, change) in &changes {
                let original = fs::read(path).unwrap();
                let (target, change) = (path.clone(), *change);
                assert!(
                    refuses_a_change_within_one_answer(
                        account,
                        access,
                        between,
                        [&|| true, &|| true],
                        move || change(&target),
                    ),
                    "a changed original was accepted {between:?}"
                );
                fs::write(path, original).unwrap();
            }
            // The visit, or the decision which writes, can also end meanwhile.
            for lost in ["visit", "decision"] {
                let [visit, decision] = [(); 2].map(|()| Rc::new(Cell::new(true)));
                let ends = Rc::clone(if lost == "visit" { &visit } else { &decision });
                assert!(
                    refuses_a_change_within_one_answer(
                        account,
                        access,
                        between,
                        [&|| visit.get(), &|| decision.get()],
                        move || ends.set(false),
                    ),
                    "a lost {lost} was accepted {between:?}"
                );
            }
        }
    }
    // Every original is back in place, so the store is readable again.
    with_protected_writing(&config, &location, WritingAccess::Read, |owner| {
        report_store::with_existing(owner, |pair, _| {
            assert!(pair.is_some());
            Ok(())
        })
    })
    .unwrap();
    println!(
        "\nKAREERO_REPORT_STORAGE_CHECK a_change_between_two_checks_of_one_answer_is_refused_in_that_answer"
    );
}

fn confirmed_for_writing(location: &Path, config: &Path) -> PathBuf {
    let owner = ApplicantSetupReviews::default();
    let ReviewStatus::Generation { generation } = owner.review(ReviewAction::ReadGeneration, None)
    else {
        panic!("review generation")
    };
    let ReviewStatus::NamedProposal { presentation } = owner.review_for_window(
        ReviewAction::ReviewNamedNewForWriting {
            request: Request {
                predecessor: generation,
                request_id: Uuid::new_v4(),
            },
            display_name: "Synthetic applicant".into(),
        },
        Some(location),
        Some(config),
    ) else {
        panic!("original named Review")
    };
    let (confirmed, prepared) =
        owner.confirm_named_with_writing(config, location, presentation.review_id);
    assert!(matches!(
        confirmed,
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    assert_eq!(prepared, Some(true));
    settled_writing(location, config)
}

#[test]
fn recorded_applications_are_read_and_changed_after_the_disk_is_renumbered() {
    if isolated_application_paths().is_none() {
        return;
    }
    // The new numbers reach every thread, so the journey has its own process.
    let (_, module) = module_path!().split_once("::").unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("{module}::{}", renumbered::CHILD),
            "--ignored",
            "--show-output",
            "--test-threads=1",
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success()
            && stdout
                .lines()
                .filter(|line| *line == renumbered::COMPLETE)
                .count()
                == 1,
        "the renumbered report journey failed after: {}",
        stdout
            .lines()
            .rfind(|line| line.starts_with("KAREERO_REPORT_PROGRESS "))
            .unwrap_or("enrollment"),
    );
    println!(
        "\nKAREERO_REPORT_STORAGE_CHECK recorded_applications_are_read_and_changed_after_the_disk_is_renumbered"
    );
}

#[test]
fn each_fact_of_a_first_report_save_refuses_in_its_own_answer() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    let writing = confirmed_for_writing(&location, &config);
    assert_unused_report_storage(&location, &config, &writing);
    crate::saved_goal_entries::refuse_each_fact_of_a_first_report_save(&location, &config);
    println!(
        "\nKAREERO_REPORT_STORAGE_CHECK each_fact_of_a_first_report_save_refuses_in_its_own_answer"
    );
}

const ORDINARY_RECEIPTS: &str = "ordinary-report-receipts.json";

#[test]
#[ignore = "requires the fresh isolated account for the original report writer"]
fn save_reports_from_the_actual_selected_goal() {
    use crate::saved_goal_entries::write_ordinary_reports;
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let (location, config) =
        isolated_application_paths().expect("marked isolated Linux account case");
    let case = PathBuf::from(std::env::var_os("KAREERO_ACCOUNT_REVIEW_CASE").unwrap());
    let writing = confirmed_for_writing(&location, &config);
    println!("\nKAREERO_REPORT_PROGRESS writer enrollment");
    assert_unused_report_storage(&location, &config, &writing);
    println!("\nKAREERO_REPORT_PROGRESS writer unused_witness");
    let evidence = write_ordinary_reports(&location, &config);
    let bytes = serde_json::to_vec(&evidence).unwrap();
    assert!(bytes.len() <= 64 * 1024);
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(case.join(ORDINARY_RECEIPTS))
        .unwrap();
    file.write_all(&bytes).unwrap();
    file.sync_all().unwrap();
    File::open(case).unwrap().sync_all().unwrap();
    assert!(fs::read(location.join("old-saved-item")).unwrap() == b"synthetic existing saved item");
    println!("\nKAREERO_REPORT_PROGRESS writer handoff");
    println!("\nKAREERO_PERSONAL_APPLICATION_CHECK writer originals=2 namesakes=1");
}

#[test]
#[ignore = "launched in a fresh process after the original report writer exits"]
fn read_reports_from_the_actual_selected_goal_in_a_new_process() {
    use crate::saved_goal_entries::{OrdinaryReportEvidence, read_ordinary_reports};
    use std::os::unix::fs::OpenOptionsExt;
    let (location, config) =
        isolated_application_paths().expect("marked isolated Linux account case");
    let case = PathBuf::from(std::env::var_os("KAREERO_ACCOUNT_REVIEW_CASE").unwrap());
    let receipt_path = case.join(ORDINARY_RECEIPTS);
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(receipt_path)
        .unwrap();
    let metadata = file.metadata().unwrap();
    assert!(
        metadata.is_file()
            && metadata.nlink() == 1
            && metadata.mode() & 0o7777 == 0o600
            && metadata.len() <= 64 * 1024
    );
    let evidence: OrdinaryReportEvidence = serde_json::from_reader(file).unwrap();
    println!("\nKAREERO_REPORT_PROGRESS reader handoff");
    read_ordinary_reports(&location, &config, &evidence);
    assert!(fs::read(location.join("old-saved-item")).unwrap() == b"synthetic existing saved item");
    println!("\nKAREERO_REPORT_PROGRESS reader complete");
    println!("\nKAREERO_PERSONAL_APPLICATION_CHECK reader originals=2 namesakes=1");
}

fn with_original_report_handoff(
    visit: impl FnOnce(&Path, &Path, &crate::saved_goal_entries::OrdinaryReportEvidence),
) {
    use std::os::unix::fs::{FileExt, OpenOptionsExt};
    let (location, config) =
        isolated_application_paths().expect("marked isolated Linux account case");
    let case = PathBuf::from(std::env::var_os("KAREERO_ACCOUNT_REVIEW_CASE").unwrap());
    let receipt_path = case.join(ORDINARY_RECEIPTS);
    let open = || {
        fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&receipt_path)
            .unwrap()
    };
    let identity = |file: &File| {
        let metadata = file.metadata().unwrap();
        assert!(
            metadata.is_file()
                && metadata.uid() == unsafe { libc::geteuid() }
                && metadata.nlink() == 1
                && metadata.mode() & 0o7777 == 0o600
                && (1..=64 * 1024).contains(&metadata.len())
        );
        (
            metadata.dev(),
            metadata.ino(),
            metadata.len(),
            metadata.mtime(),
            metadata.mtime_nsec(),
            metadata.ctime(),
            metadata.ctime_nsec(),
        )
    };
    let bytes = |file: &File| {
        let before = identity(file);
        let mut contents = vec![0; usize::try_from(before.2).unwrap()];
        file.read_exact_at(&mut contents, 0).unwrap();
        assert!(identity(file) == before);
        contents
    };
    let original = open();
    let witness = identity(&original);
    let body = bytes(&original);
    let evidence = serde_json::from_slice(&body)
        .unwrap_or_else(|_| panic!("original report handoff is malformed"));
    assert!(identity(&original) == witness);
    let named = open();
    assert!(identity(&named) == witness && bytes(&named) == body);
    assert!(fs::read(location.join("old-saved-item")).unwrap() == b"synthetic existing saved item");
    visit(&location, &config, &evidence);
    let reopened = open();
    assert!(identity(&original) == witness && identity(&reopened) == witness);
    assert!(bytes(&original) == body && bytes(&reopened) == body);
    assert!(identity(&original) == witness && identity(&reopened) == witness);
    assert!(fs::read(location.join("old-saved-item")).unwrap() == b"synthetic existing saved item");
}

#[test]
#[ignore = "launched after the original writer and reader retire"]
fn change_one_report_on_the_actual_selected_goal() {
    with_original_report_handoff(|profile, config, evidence| {
        println!("\nKAREERO_REPORT_PROGRESS editor handoff");
        crate::saved_goal_entries::change_ordinary_reports(profile, config, evidence);
    });
    println!("\nKAREERO_REPORT_PROGRESS editor complete");
    println!(
        "\nKAREERO_PERSONAL_APPLICATION_CHECK editor originals=2 revisions=3 namesakes=1 responses=1"
    );
}

#[test]
#[ignore = "launched in a fresh process after the original report editor retires"]
fn read_the_original_and_its_changes_in_a_new_process() {
    with_original_report_handoff(|profile, config, evidence| {
        println!("\nKAREERO_REPORT_PROGRESS verifier handoff");
        crate::saved_goal_entries::verify_ordinary_report_changes(profile, config, evidence);
    });
    println!("\nKAREERO_REPORT_PROGRESS verifier complete");
    println!(
        "\nKAREERO_PERSONAL_APPLICATION_CHECK verifier originals=2 revisions=3 namesakes=1 responses=1"
    );
}

mod accepted_campaign_mail;
mod renumbered;

#[test]
#[ignore = "one verified process in the registered interrupted report journey"]
fn retain_the_interrupted_personal_report() {
    with_original_report_handoff(|profile, config, evidence| {
        println!("\nKAREERO_REPORT_PROGRESS retainer handoff");
        crate::saved_goal_entries::retain_the_interrupted_personal_report(
            profile, config, evidence,
        );
    });
    println!("\nKAREERO_REPORT_PROGRESS retainer complete");
    println!("\nKAREERO_PERSONAL_APPLICATION_CHECK retainer originals=3 reports=2 namesakes=1");
}

#[test]
#[ignore = "one verified process in the registered interrupted report journey"]
fn resolve_the_interrupted_personal_report_after_restart() {
    with_original_report_handoff(|profile, config, evidence| {
        println!("\nKAREERO_REPORT_PROGRESS resolver handoff");
        crate::saved_goal_entries::resolve_the_interrupted_personal_report_after_restart(
            profile, config, evidence,
        );
    });
    println!("\nKAREERO_REPORT_PROGRESS resolver complete");
    println!("\nKAREERO_PERSONAL_APPLICATION_CHECK resolver originals=3 reports=2 namesakes=1");
}

#[test]
#[ignore = "one verified process in the registered interrupted report journey"]
fn retry_the_verified_personal_report_after_restart() {
    with_original_report_handoff(|profile, config, evidence| {
        println!("\nKAREERO_REPORT_PROGRESS retrier handoff");
        crate::saved_goal_entries::retry_the_verified_personal_report_after_restart(
            profile, config, evidence,
        );
    });
    println!("\nKAREERO_REPORT_PROGRESS retrier complete");
    println!(
        "\nKAREERO_PERSONAL_APPLICATION_CHECK retrier originals=3 reports=3 namesakes=1 responses=2"
    );
}

#[test]
#[ignore = "one verified process in the registered interrupted report journey"]
fn read_the_recovered_personal_report_after_restart() {
    with_original_report_handoff(|profile, config, evidence| {
        println!("\nKAREERO_REPORT_PROGRESS witness handoff");
        crate::saved_goal_entries::read_the_recovered_personal_report_after_restart(
            profile, config, evidence,
        );
    });
    println!("\nKAREERO_REPORT_PROGRESS witness complete");
    println!(
        "\nKAREERO_PERSONAL_APPLICATION_CHECK witness originals=3 reports=3 namesakes=1 responses=2"
    );
}
