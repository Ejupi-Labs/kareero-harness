use super::*;
use linux::binding_fault;
use private_sqlite::PreparedPairUse;
use std::{os::unix::fs::DirBuilderExt, time::Duration};

const MAIN: &str = "applicant-registry.sqlite3";
const JOURNAL: &str = "applicant-registry.sqlite3-journal";
const CONTROL_FILES: [&str; 2] = ["original.json", "applicant-preparation.log"];
const PAIR_FILES: [&str; 2] = [MAIN, JOURNAL];
const WAIT: Duration = Duration::from_secs(8);

fn boundary_fixture(location: &Path) -> PathBuf {
    location.parent().unwrap().parent().unwrap().to_owned()
}

fn directory(path: &Path) {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
        .unwrap();
}

fn copy_files(from: &Path, to: &Path, names: &[&str]) {
    directory(to);
    for name in names {
        fs::copy(from.join(name), to.join(name)).unwrap();
    }
}

fn snapshot(path: &Path, names: &[&str]) -> Vec<(ObjectWitness, Vec<u8>)> {
    names
        .iter()
        .map(|name| {
            let path = path.join(name);
            let held = File::open(&path).unwrap();
            (
                ObjectWitness::original(&held, false).unwrap(),
                fs::read(&path).unwrap(),
            )
        })
        .collect()
}

fn assert_scope_held(
    owner: &ApplicantSetupReviews,
    config: &Path,
    location: &Path,
    original: Uuid,
) {
    assert!(matches!(
        owner.check_named(config, location, original),
        NamedEnrollmentResult::Held
            | NamedEnrollmentResult::Pending { .. }
            | NamedEnrollmentResult::Unfinished { .. }
    ));
}

#[test]
#[ignore = "needs an isolated account"]
fn identical_confirmation_during_binding_returns_pending_and_then_exact_receipt() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, presentation) = begin_named_window(&reviews, &location, &config);
    let id = presentation.review_id;
    std::thread::scope(|scope| {
        let (entered, waiting) = std::sync::mpsc::channel();
        let (resume, next) = std::sync::mpsc::channel();
        let (config_ref, location_ref, reviews_ref) = (&config, &location, &reviews);
        let winner = scope.spawn(move || {
            reviews_ref.confirm_named_observed(config_ref, location_ref, id, |cut| {
                if cut == Cut::BindingAdmitted {
                    entered.send(()).unwrap();
                    next.recv_timeout(WAIT).unwrap();
                }
            })
        });
        waiting.recv_timeout(WAIT).unwrap();
        assert!(matches!(reviews.confirm_named(&config, &location, id),
            NamedEnrollmentResult::Pending { review_id } if review_id == id));
        resume.send(()).unwrap();
        let NamedEnrollmentResult::Confirmed {
            receipt,
            presentation: verified,
            ..
        } = winner.join().unwrap()
        else {
            panic!("the one original must commit")
        };
        assert_eq!(verified, presentation);
        let root = reserved_child(&config, &location);
        let settled = snapshot(&root, &PAIR_FILES);
        let control = original_bytes(&config);
        assert!(matches!(reviews.confirm_named(&config, &location, id),
            NamedEnrollmentResult::Confirmed { receipt: same, presentation: scope, .. } if same == receipt && scope == presentation));
        assert_eq!(snapshot(&root, &PAIR_FILES), settled);
        assert_eq!(original_bytes(&config), control);
        assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    });
}

#[test]
#[ignore = "needs an isolated account"]
fn physically_replacing_and_restoring_control_withholds_warm_original() {
    substitute_warm_storage(true, &CONTROL_FILES);
}

#[test]
#[ignore = "needs an isolated account"]
fn physically_replacing_and_restoring_registry_main_withholds_warm_original() {
    substitute_warm_storage(false, &[MAIN]);
}

#[test]
#[ignore = "needs an isolated account"]
fn physically_replacing_and_restoring_journal_withholds_warm_original() {
    substitute_warm_storage(false, &[JOURNAL]);
}

fn substitute_warm_storage(control: bool, names: &[&str]) {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    assert!(matches!(
        reviews.confirm_named(&config, &location, original.review_id),
        NamedEnrollmentResult::Confirmed { .. }
    ));
    let originals = if control {
        config.join("applicant-enrollment")
    } else {
        reserved_child(&config, &location)
    };
    let saved = boundary_fixture(&location).join("retained-originals");
    let substitutes = boundary_fixture(&location).join("physical-substitutes");
    directory(&saved);
    copy_files(&originals, &substitutes, names);
    let original_files = snapshot(&originals, names);
    let replacement_files = snapshot(&substitutes, names);
    for ((original_id, original_bytes), (replacement_id, replacement_bytes)) in
        original_files.iter().zip(&replacement_files)
    {
        assert_ne!(original_id, replacement_id);
        assert_eq!(original_bytes, replacement_bytes);
    }
    for name in names {
        fs::rename(originals.join(name), saved.join(name)).unwrap();
        fs::rename(substitutes.join(name), originals.join(name)).unwrap();
    }
    assert_scope_held(&reviews, &config, &location, original.review_id);
    assert_eq!(snapshot(&originals, names), replacement_files);
    assert_eq!(snapshot(&saved, names), original_files);
    for name in names {
        fs::rename(originals.join(name), substitutes.join(name)).unwrap();
        fs::rename(saved.join(name), originals.join(name)).unwrap();
    }
    // Restoring names cannot undo the loss of this live owner's continuity.
    assert_scope_held(&reviews, &config, &location, original.review_id);
    assert_eq!(snapshot(&originals, names), original_files);
    assert_eq!(snapshot(&substitutes, names), replacement_files);
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

fn counts_at(database: &Path, access: rusqlite::OpenFlags) -> [i64; 4] {
    let connection = rusqlite::Connection::open_with_flags(database, access).unwrap();
    [
        "SELECT count(*) FROM applicant_bindings",
        "SELECT count(*) FROM applicant_selection",
        "SELECT count(*) FROM applicant_receipts",
        "SELECT count(*) FROM applicant_namespace_intents",
    ]
    .map(|query| {
        connection
            .query_row(query, [], |row| row.get::<_, i64>(0))
            .unwrap()
    })
}

fn read_counts(path: &Path) -> [i64; 4] {
    counts_at(&path.join(MAIN), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
}

fn recover_comparison_copy(original: &Path, destination: &Path) -> [i64; 4] {
    copy_files(original, destination, &PAIR_FILES);
    counts_at(
        &destination.join(MAIN),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )
}

#[test]
#[ignore = "needs an isolated account"]
fn restoring_a_substituted_pair_at_the_binding_header_cut_cannot_settle() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    let scratch = boundary_fixture(&location);
    let substitutes = scratch.join("binding-substitutes");
    let parked = scratch.join("binding-originals");
    directory(&parked);
    let reached = std::rc::Rc::new(std::cell::Cell::new(false));
    let before = std::cell::RefCell::new(None);
    let result = reviews.confirm_named_observed(&config, &location, original.review_id, |cut| {
        if cut != Cut::BindingAdmitted {
            return;
        }
        let registry = reserved_child(&config, &location);
        copy_files(&registry, &substitutes, &PAIR_FILES);
        before.replace(Some(snapshot(&substitutes, &PAIR_FILES)));
        let (substitutes, parked, reached) = (substitutes.clone(), parked.clone(), reached.clone());
        binding_fault::install(move |point| {
            if point != PreparedPairUse::BeforeHeaderInvalidation || reached.replace(true) {
                return;
            }
            // Rename only. A second ordinary open/close of main on this thread
            // could release SQLite's process locks while its pager is active.
            for name in PAIR_FILES {
                fs::rename(registry.join(name), parked.join(name)).unwrap();
                fs::rename(substitutes.join(name), registry.join(name)).unwrap();
            }
            for name in PAIR_FILES {
                fs::rename(registry.join(name), substitutes.join(name)).unwrap();
                fs::rename(parked.join(name), registry.join(name)).unwrap();
            }
        });
    });
    binding_fault::clear();
    assert!(
        reached.get(),
        "the original binding pager reached header invalidation"
    );
    let status = match result {
        NamedEnrollmentResult::Held => "held",
        NamedEnrollmentResult::Pending { .. } => "pending",
        NamedEnrollmentResult::Confirmed { .. } => "confirmed",
        NamedEnrollmentResult::Original { .. } => "original",
        NamedEnrollmentResult::Ready => "ready",
        _ => panic!("a live confirmation cannot disclose a returning choice"),
    };
    let registry = reserved_child(&config, &location);
    let original_pair = snapshot(&registry, &PAIR_FILES);
    let recovered = recover_comparison_copy(&registry, &scratch.join("binding-recovery-probe"));
    let alternative = read_counts(&substitutes);
    eprintln!(
        "Binding header cut result: {status}; original recovery copy counts: {recovered:?}; replacement counts: {alternative:?}"
    );
    // The restored name cannot renew this live owner's physical proof. The
    // command may withhold the original entirely or retain it as pending.
    assert!(matches!(status, "held" | "pending"));
    assert_scope_held(&reviews, &config, &location, original.review_id);
    assert_eq!(recovered, [0, 0, 0, 1]);
    assert_eq!(snapshot(&registry, &PAIR_FILES), original_pair);
    assert_eq!(
        snapshot(&substitutes, &PAIR_FILES),
        before.into_inner().unwrap()
    );
    assert_eq!(alternative, [0, 0, 0, 1]);
}

#[test]
#[ignore = "launched in a separate process by the named original interruption cases"]
fn stop_named_owner_at_the_original_binding_boundary() {
    let (location, config) = isolated_application_paths();
    let scratch = boundary_fixture(&location);
    let point = env::var("KAREERO_NAMED_BINDING_STOP").unwrap();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    fs::write(
        scratch.join("named-interrupted-review"),
        original.review_id.to_string(),
    )
    .unwrap();
    let result = reviews.confirm_named_observed(&config, &location, original.review_id, |cut| {
        if cut != Cut::BeforeBindingAdmission {
            return;
        }
        let registry = reserved_child(&config, &location);
        copy_files(&registry, &scratch.join("before-binding-copy"), &PAIR_FILES);
        let (stop, code) = match point.as_str() {
            "prebinding" => std::process::exit(81),
            "before-header" => (PreparedPairUse::BeforeHeaderInvalidation, 82),
            "after-sync" => (PreparedPairUse::AfterHeaderSync, 83),
            _ => panic!("unknown binding boundary"),
        };
        binding_fault::install(move |point| {
            if point == stop {
                std::process::exit(code);
            }
        });
    });
    let _ = result;
    panic!("named process did not stop at the required boundary");
}

#[test]
#[ignore = "needs an isolated account"]
fn cold_start_after_named_prebinding_interrupt_leaves_original_held() {
    compare_interrupted_named_binding("prebinding", 81, [0, 0, 0, 1]);
}

#[test]
#[ignore = "needs an isolated account"]
fn cold_start_before_binding_header_invalidation_holds_the_original() {
    compare_interrupted_named_binding("before-header", 82, [0, 0, 0, 1]);
}

#[test]
#[ignore = "needs an isolated account"]
fn cold_start_after_binding_header_sync_preserves_commit_but_holds_owner() {
    compare_interrupted_named_binding("after-sync", 83, [1, 1, 1, 1]);
}

fn compare_interrupted_named_binding(point: &str, code: i32, expected: [i64; 4]) {
    let (location, config) = isolated_application_paths();
    let scratch = boundary_fixture(&location);
    let saved_item = fs::read(location.join("old-saved-item")).unwrap();
    let test = concat!(
        module_path!(),
        "::stop_named_owner_at_the_original_binding_boundary"
    );
    let result = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            test.split_once("::").unwrap().1,
            "--ignored",
            "--test-threads=1",
        ])
        .env("KAREERO_NAMED_BINDING_STOP", point)
        .output()
        .unwrap();
    assert_eq!(
        result.status.code(),
        Some(code),
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );

    let id =
        Uuid::parse_str(&fs::read_to_string(scratch.join("named-interrupted-review")).unwrap())
            .unwrap();
    let registry = reserved_child(&config, &location);
    let comparison = scratch.join("before-binding-copy");
    let original = snapshot(&registry, &PAIR_FILES);
    let alternative = snapshot(&comparison, &PAIR_FILES);
    let original_control = original_bytes(&config);
    assert_ne!(original[0].0, alternative[0].0);
    assert_ne!(original[1].0, alternative[1].0);
    assert_eq!(read_counts(&comparison), [0, 0, 0, 1]);

    let fresh = ApplicantSetupReviews::default();
    assert!(matches!(
        fresh.first_use_status(&config, &location),
        NamedEnrollmentResult::Held
    ));
    assert!(matches!(
        fresh.check_named(&config, &location, id),
        NamedEnrollmentResult::Held
    ));
    assert!(matches!(
        fresh.confirm_named(&config, &location, id),
        NamedEnrollmentResult::Held
    ));
    let ReviewStatus::Generation { generation } = fresh.review(ReviewAction::ReadGeneration, None)
    else {
        panic!("review generation")
    };
    assert!(matches!(
        fresh.review_for_window(
            ReviewAction::ReviewNamedNew {
                request: Request {
                    predecessor: generation,
                    request_id: Uuid::new_v4()
                },
                display_name: "Different synthetic applicant".into(),
            },
            Some(&location),
            Some(&config),
        ),
        ReviewStatus::Unavailable
    ));
    // The guarded original stays untouched, including a hot original journal.
    // Probe SQLite recovery only on a separate explicitly disposable copy.
    assert_eq!(
        recover_comparison_copy(&registry, &scratch.join("cold-recovery-probe")),
        expected
    );
    if point != "before-header" {
        assert_eq!(read_counts(&registry), expected);
    }
    assert_eq!(snapshot(&registry, &PAIR_FILES), original);
    assert_eq!(snapshot(&comparison, &PAIR_FILES), alternative);
    assert_eq!(original_bytes(&config), original_control);
    assert_eq!(
        fs::read(location.join("old-saved-item")).unwrap(),
        saved_item
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn indistinguishable_legacy_and_lost_enrollment_hold_old_scope_then_allow_only_new_identity() {
    use crate::{goal_store::GoalStore, goals::CreateGoalInput};
    let (location, config) = isolated_application_paths();
    let scratch = boundary_fixture(&location);
    let legacy_location = scratch.join("legacy-data/com.ejupilabs.kareero");
    let legacy_config = scratch.join("legacy-config/com.ejupilabs.kareero");
    directory(legacy_config.parent().unwrap());
    let saved = GoalStore::new(&location)
        .create_goal(CreateGoalInput {
            id: Uuid::new_v4().to_string(),
            title: "Synthetic original saved goal".into(),
            aim: None,
        })
        .unwrap();
    let saved_names = ["goals.sqlite3", "old-saved-item"];
    copy_files(&location, &legacy_location, &saved_names);
    let original_saved = snapshot(&location, &saved_names);
    let legacy_saved = snapshot(&legacy_location, &saved_names);
    for ((_, original), (_, legacy)) in original_saved.iter().zip(&legacy_saved) {
        assert_eq!(original, legacy);
    }

    let prior = ApplicantSetupReviews::default();
    let (_, old_review) = begin_named_window(&prior, &location, &config);
    let NamedEnrollmentResult::Confirmed {
        receipt: old_receipt,
        ..
    } = prior.confirm_named(&config, &location, old_review.review_id)
    else {
        panic!("prior enrollment must exist before simulating total loss")
    };
    let old_registry = reserved_child(&config, &location);
    let old_pair = snapshot(&old_registry, &PAIR_FILES);
    let old_control = snapshot(&config.join("applicant-enrollment"), &CONTROL_FILES);
    let old_writing = only_writing_root(&old_registry);
    let original_writing_id =
        ObjectWitness::original(&File::open(&old_writing).unwrap(), true).unwrap();
    let marker = b"synthetic writing from the lost original";
    fs::write(old_writing.join("prior-writing-marker"), marker).unwrap();
    drop(prior);

    let lost = scratch.join("withheld-enrollment");
    directory(&lost);
    fs::rename(&old_registry, lost.join("registry-workspace")).unwrap();
    fs::rename(&config, lost.join("application-config")).unwrap();
    assert!(!config.exists());
    assert!(!legacy_config.exists());
    assert_eq!(
        fs::read_dir(&location).unwrap().count(),
        fs::read_dir(&legacy_location).unwrap().count()
    );

    let mut ids = vec![old_receipt.applicant_id];
    let mut roots = vec![original_writing_id];
    for (app, control, before) in [
        (&location, &config, original_saved),
        (&legacy_location, &legacy_config, legacy_saved),
    ] {
        let fresh = ApplicantSetupReviews::default();
        assert!(matches!(
            fresh.check_named(control, app, old_review.review_id),
            NamedEnrollmentResult::Held
        ));
        assert!(matches!(
            fresh.confirm_named(control, app, old_review.review_id),
            NamedEnrollmentResult::Held
        ));
        assert_eq!(
            GoalStore::new(app).get_existing_goal(&saved.id).unwrap(),
            saved
        );
        assert_eq!(snapshot(app, &saved_names), before);
        assert!(!control.exists());
        assert_eq!(fs::read_dir(app).unwrap().count(), saved_names.len());

        assert!(matches!(
            fresh.first_use_status(control, app),
            NamedEnrollmentResult::Ready
        ));
        let (_, new_review) = begin_named_window(&fresh, app, control);
        assert_ne!(new_review.review_id, old_review.review_id);
        let NamedEnrollmentResult::Confirmed { receipt, .. } =
            fresh.confirm_named(control, app, new_review.review_id)
        else {
            panic!("only an exact new separate identity may bind")
        };
        assert!(!ids.contains(&receipt.applicant_id));
        assert_ne!(
            receipt.enrollment_generation,
            old_receipt.enrollment_generation
        );
        ids.push(receipt.applicant_id);
        let registry = reserved_child(control, app);
        let writing = only_writing_root(&registry);
        let identity = ObjectWitness::original(&File::open(&writing).unwrap(), true).unwrap();
        assert!(!roots.contains(&identity));
        roots.push(identity);
        assert_eq!(fs::read_dir(writing).unwrap().count(), 0);
        assert!(matches!(
            fresh.check_named(control, app, old_review.review_id),
            NamedEnrollmentResult::Held
        ));
        assert_eq!(read_counts(&registry), [1, 1, 1, 1]);
        assert_eq!(snapshot(app, &saved_names), before);
    }
    assert_eq!(
        fs::read(
            lost.join("registry-workspace")
                .join(old_writing.file_name().unwrap())
                .join("prior-writing-marker")
        )
        .unwrap(),
        marker
    );
    assert_eq!(read_counts(&lost.join("registry-workspace")), [1, 1, 1, 1]);
    assert_eq!(
        snapshot(&lost.join("registry-workspace"), &PAIR_FILES),
        old_pair
    );
    assert_eq!(
        snapshot(
            &lost.join("application-config/applicant-enrollment"),
            &CONTROL_FILES
        ),
        old_control
    );
}

fn only_writing_root(registry: &Path) -> PathBuf {
    let mut directories = fs::read_dir(registry)
        .unwrap()
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().unwrap().is_dir());
    let writing = directories.next().unwrap().path();
    assert!(directories.next().is_none());
    writing
}
