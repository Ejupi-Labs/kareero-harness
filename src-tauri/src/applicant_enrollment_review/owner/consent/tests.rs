use super::*;
use crate::applicant_enrollment_bootstrap::linux::{
    self, PreparationStatus, anchor::AccountControlOwner,
};
use std::{
    env, fs,
    os::{fd::AsRawFd, unix::fs::PermissionsExt},
    path::PathBuf,
    process::Command,
};

fn isolated_application_paths() -> (PathBuf, PathBuf) {
    let root = PathBuf::from(
        env::var_os("KAREERO_ACCOUNT_REVIEW_CASE").expect("this test needs an isolated account"),
    );
    assert!(
        root.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("kareero-account-review-"))
    );
    let data = PathBuf::from(env::var_os("XDG_DATA_HOME").expect("isolated data root"));
    let config = PathBuf::from(env::var_os("XDG_CONFIG_HOME").expect("isolated config root"));
    assert_eq!(data, root.join("data"));
    assert_eq!(config, root.join("config"));
    assert!(root.join("owned-test-case").is_file());
    // Tauri's app_local_data_dir and app_config_dir use these same dirs
    // platform resolvers and append the packaged application identifier.
    assert_eq!(dirs::data_local_dir().unwrap(), data);
    assert_eq!(dirs::config_dir().unwrap(), config);
    (
        data.join("com.ejupilabs.kareero"),
        config.join("com.ejupilabs.kareero"),
    )
}

fn begin(reviews: &ApplicantSetupReviews, location: &Path) -> (Request, Uuid, Uuid) {
    let ReviewStatus::Generation { generation } =
        reviews.review(ReviewAction::ReadGeneration, None)
    else {
        panic!("expected review generation")
    };
    let request = Request {
        predecessor: generation,
        request_id: Uuid::new_v4(),
    };
    let ReviewStatus::Proposed {
        operation,
        generation,
    } = reviews.review(ReviewAction::ReviewDistinctNew { request }, Some(location))
    else {
        panic!("expected real ordinary account workspace to be supported")
    };
    (request, operation, generation)
}

fn original_bytes(config: &Path) -> (Vec<u8>, Vec<u8>) {
    let parent = config.join("applicant-enrollment");
    (
        fs::read(parent.join("original.json")).unwrap(),
        fs::read(parent.join("applicant-preparation.log")).unwrap(),
    )
}

fn begin_named(
    reviews: &ApplicantSetupReviews,
    location: &Path,
) -> (Request, ApplicantReviewPresentation) {
    let ReviewStatus::Generation { generation } =
        reviews.review(ReviewAction::ReadGeneration, None)
    else {
        panic!("expected review generation");
    };
    let request = Request {
        predecessor: generation,
        request_id: Uuid::new_v4(),
    };
    let ReviewStatus::NamedProposal { presentation } = reviews.review(
        ReviewAction::ReviewNamedNew {
            request,
            display_name: "Amélie Sàndor".into(),
        },
        Some(location),
    ) else {
        panic!("expected the actual synthetic account workspace to be supported");
    };
    (request, presentation)
}

fn wait_for_withdrawal_to_reach_consent(reviews: &ApplicantSetupReviews) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match reviews.0.try_lock() {
            Err(std::sync::TryLockError::WouldBlock) => break,
            Err(std::sync::TryLockError::Poisoned(_)) => panic!("proposal mutex poisoned"),
            Ok(_) => {
                assert!(
                    std::time::Instant::now() < deadline,
                    "withdrawal did not arrive"
                );
                std::thread::yield_now();
            }
        }
    }
}

fn assert_original_named_pair(config: &Path, location: &Path) {
    let path = reserved_child(config, location);
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(fs::read_dir(&path).unwrap().count(), 2);
    for leaf in [
        "applicant-registry.sqlite3",
        "applicant-registry.sqlite3-journal",
    ] {
        let file = fs::File::open(path.join(leaf)).unwrap();
        assert_eq!(file.metadata().unwrap().len(), 0);
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        ObjectWitness::original(&file, false).unwrap();
    }
    assert_eq!(fs::read_dir(location).unwrap().count(), 2);
    assert_eq!(
        fs::read(location.join("old-saved-item")).unwrap(),
        b"synthetic existing saved item"
    );
    let events = original_events(config);
    let names: Vec<_> = events
        .iter()
        .map(|event| event["event"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "workspace_reserved",
            "creating_workspace",
            "workspace_durable",
            "reserved",
            "creating_registry",
            "registry_durable",
            "creating_journal",
            "journal_durable",
        ]
    );
    assert_eq!(events[0]["reviewed"], events[3]["reviewed"]);
    assert_eq!(events[2]["original"], events[3]["origin"]["workspace"]);
}

#[test]
#[ignore = "needs an isolated account"]
fn withdrawal_after_config_sync_stops_control_admission() {
    let (location, config) = isolated_application_paths();
    assert!(!config.exists());
    withdraw_during_named_confirmation(&location, &config, Cut::ConfigurationDirectoryDurable);
    assert!(config.is_dir());
    assert_eq!(
        fs::read_dir(&config).unwrap().count(),
        0,
        "withdrawal must stop the control directory"
    );
    assert_eq!(fs::read_dir(&location).unwrap().count(), 1);
    assert_eq!(
        fs::read(location.join("old-saved-item")).unwrap(),
        b"synthetic existing saved item"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn withdrawal_after_control_sync_stops_original_reservation() {
    let (location, config) = isolated_application_paths();
    assert!(!config.exists());
    withdraw_during_named_confirmation(&location, &config, Cut::ControlDirectoryDurable);
    let control = config.join("applicant-enrollment");
    assert!(control.is_dir());
    assert_eq!(fs::read_dir(control).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&location).unwrap().count(), 1);
    assert_eq!(
        fs::read(location.join("old-saved-item")).unwrap(),
        b"synthetic existing saved item"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn withdrawal_before_binding_admission_preserves_only_the_original_provisional_effects() {
    let (location, config) = isolated_application_paths();
    let (reviews, review_id) =
        withdraw_during_named_confirmation(&location, &config, Cut::BeforeBindingAdmission);
    let before = original_settlement_counts(&config, &location);
    assert_eq!(before, [0, 0, 0, 1]);
    assert!(matches!(
        reviews.check_named(&config, &location, review_id),
        NamedEnrollmentResult::Unfinished { .. }
    ));
    assert_eq!(original_settlement_counts(&config, &location), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn binding_admitted_before_withdrawal_commits_once_without_releasing_the_retired_reply() {
    let (location, config) = isolated_application_paths();
    let (reviews, review_id) =
        withdraw_during_named_confirmation(&location, &config, Cut::BindingAdmitted);
    let before = original_settlement_counts(&config, &location);
    assert_eq!(before, [1, 1, 1, 1]);
    assert!(matches!(reviews.check_named(&config, &location, review_id),
        NamedEnrollmentResult::Confirmed { review_id: exact, .. } if exact == review_id));
    assert_eq!(original_settlement_counts(&config, &location), before);
}

fn withdraw_during_named_confirmation(
    location: &Path,
    config: &Path,
    at: Cut,
) -> (ApplicantSetupReviews, Uuid) {
    let reviews = ApplicantSetupReviews::default();
    let (request, presentation) = begin_named_window(&reviews, location, config);
    let review_id = presentation.review_id;
    let proposal = reviews.0.lock().unwrap().proposal.clone().unwrap();
    std::thread::scope(|scope| {
        let (entered, waiting) = std::sync::mpsc::channel();
        let (resume, next) = std::sync::mpsc::channel();
        let reviews_ref = &reviews;
        let confirm = scope.spawn(move || {
            reviews_ref.confirm_named_observed(config, location, review_id, |cut| {
                if cut == at {
                    entered.send(()).unwrap();
                    next.recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                }
            })
        });
        waiting
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        let withdraw = scope.spawn(|| reviews.review(ReviewAction::Withdraw { request }, None));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !proposal.intent.withdrawal_requested.load(Ordering::Acquire) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        resume.send(()).unwrap();
        withdraw.join().unwrap();
        assert!(matches!(
            confirm.join().unwrap(),
            NamedEnrollmentResult::Held
        ));
    });
    (reviews, review_id)
}

fn original_settlement_counts(config: &Path, location: &Path) -> [i64; 4] {
    let database = reserved_child(config, location).join("applicant-registry.sqlite3");
    let opened =
        rusqlite::Connection::open_with_flags(database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    [
        "SELECT count(*) FROM applicant_bindings",
        "SELECT count(*) FROM applicant_selection",
        "SELECT count(*) FROM applicant_receipts",
        "SELECT count(*) FROM applicant_namespace_intents",
    ]
    .map(|query| {
        opened
            .query_row(query, [], |row| row.get::<_, i64>(0))
            .unwrap()
    })
}

#[test]
#[ignore = "needs an isolated account"]
fn first_same_name_contender_wins_the_original_scope() {
    compare_same_name_contenders(0);
}

#[test]
#[ignore = "needs an isolated account"]
fn second_same_name_contender_wins_the_original_scope() {
    compare_same_name_contenders(1);
}

fn compare_same_name_contenders(winner: usize) {
    let (location, config) = isolated_application_paths();
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&config)
        .unwrap();
    let reviews = std::array::from_fn::<_, 2, _>(|_| ApplicantSetupReviews::default());
    let presentations = reviews
        .each_ref()
        .map(|owner| begin_named_window(owner, &location, &config).1);
    assert_eq!(presentations[0].display_name, presentations[1].display_name);
    assert_ne!(
        presentations[0].workspace_code,
        presentations[1].workspace_code
    );
    std::thread::scope(|scope| {
        let (config_ref, location_ref) = (&config, &location);
        let contenders = std::array::from_fn::<_, 2, _>(|index| {
            let (entered, waiting) = std::sync::mpsc::channel();
            let (resume, next) = std::sync::mpsc::channel();
            let owner = &reviews[index];
            let review_id = presentations[index].review_id;
            let completion = scope.spawn(move || {
                owner.confirm_named_observed(config_ref, location_ref, review_id, |cut| {
                    if cut == Cut::BeforeControlDirectory {
                        entered.send(()).unwrap();
                        next.recv_timeout(std::time::Duration::from_secs(5))
                            .unwrap();
                    }
                })
            });
            (waiting, resume, completion)
        });
        let mut contenders = contenders.map(Some);
        for contender in contenders.iter().flatten() {
            contender
                .0
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
        }
        let (_, resume, completion) = contenders[winner].take().unwrap();
        resume.send(()).unwrap();
        assert!(matches!(completion.join().unwrap(),
            NamedEnrollmentResult::Confirmed { presentation, .. } if presentation == presentations[winner]));
        let loser = 1 - winner;
        let before = original_bytes(&config);
        let (_, resume, completion) = contenders[loser].take().unwrap();
        resume.send(()).unwrap();
        assert!(matches!(
            completion.join().unwrap(),
            NamedEnrollmentResult::Pending { .. } | NamedEnrollmentResult::Held
        ));
        assert!(matches!(
            reviews[loser].check_named(&config, &location, presentations[winner].review_id),
            NamedEnrollmentResult::Held
        ));
        assert_eq!(original_bytes(&config), before);
    });
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    assert_eq!(fs::read_dir(&location).unwrap().count(), 2);
}

#[test]
#[ignore = "needs an isolated account"]
fn withheld_committed_response_recovers_scope_until_owning_page_is_replaced() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (request, original) = begin_named_window(&reviews, &location, &config);
    let withheld = reviews.confirm_named(&config, &location, original.review_id);
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    reviews.review(ReviewAction::Withdraw { request }, None);
    assert!(matches!(
        reviews.first_use_status(&config, &location),
        NamedEnrollmentResult::Original { .. }
    ));
    let NamedEnrollmentResult::Confirmed {
        receipt,
        presentation,
        restart_verified: true,
        ..
    } = reviews.check_named(&config, &location, original.review_id)
    else {
        panic!("warm original must be confirmed")
    };
    assert_eq!(presentation, original);
    assert!(
        matches!(withheld, NamedEnrollmentResult::Confirmed { receipt: same, presentation: scope, restart_verified: true, .. }
        if same == receipt && scope == original)
    );
    let before = original_bytes(&config);
    std::thread::scope(|scope| {
        let (entered, waiting) = std::sync::mpsc::channel();
        let (resume, next) = std::sync::mpsc::channel();
        let (reviews_ref, config_ref, location_ref) = (&reviews, &config, &location);
        let read = scope.spawn(move || {
            reviews_ref.check_named_observed(config_ref, location_ref, original.review_id, || {
                entered.send(()).unwrap();
                next.recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap();
            })
        });
        waiting
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        reviews.page_replaced();
        resume.send(()).unwrap();
        assert!(matches!(read.join().unwrap(), NamedEnrollmentResult::Held));
    });
    assert!(matches!(
        reviews.first_use_status(&config, &location),
        NamedEnrollmentResult::Held
    ));
    assert!(matches!(
        reviews.check_named(&config, &location, original.review_id),
        NamedEnrollmentResult::Held
    ));
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    assert_eq!(original_bytes(&config), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_profile_is_needed_until_confirmed_and_unverified_once_its_receipt_fails() {
    let (location, config) = isolated_application_paths();
    println!("FIXTURE_ENTERED");
    use crate::applicant_enrollment_commands::{ApplicantProfileState, applicant_profile_state};
    let state = || applicant_profile_state(&config, &location);
    assert_eq!(state(), ApplicantProfileState::Needed);
    assert!(!config.join("applicant-enrollment").exists());
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    assert_eq!(state(), ApplicantProfileState::Needed);
    assert!(matches!(
        reviews.confirm_named(&config, &location, original.review_id),
        NamedEnrollmentResult::Confirmed { .. }
    ));
    drop(reviews);
    assert_eq!(state(), ApplicantProfileState::Confirmed);
    let receipt = config.join("applicant-enrollment/original.json");
    fs::set_permissions(&receipt, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(state(), ApplicantProfileState::Unverified);
}

fn begin_named_window(
    reviews: &ApplicantSetupReviews,
    location: &Path,
    config: &Path,
) -> (Request, ApplicantReviewPresentation) {
    let ReviewStatus::Generation { generation } =
        reviews.review(ReviewAction::ReadGeneration, None)
    else {
        panic!("review generation")
    };
    let request = Request {
        predecessor: generation,
        request_id: Uuid::new_v4(),
    };
    let ReviewStatus::NamedProposal { presentation } = reviews.review_for_window(
        ReviewAction::ReviewNamedNew {
            request,
            display_name: "Synthetic applicant".into(),
        },
        Some(location),
        Some(config),
    ) else {
        panic!("eligible original named Review")
    };
    (request, presentation)
}

#[test]
#[ignore = "needs an isolated account"]
fn named_first_use_replays_the_owned_receipt_after_back_and_holds_a_fresh_owner() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let snapshot = || {
        let control = original_bytes(&config);
        let workspace = reserved_child(&config, &location);
        (
            control,
            fs::read(workspace.join("applicant-registry.sqlite3")).unwrap(),
            fs::read(workspace.join("applicant-registry.sqlite3-journal")).unwrap(),
        )
    };
    assert!(matches!(
        reviews.first_use_status(&config, &location),
        NamedEnrollmentResult::Ready
    ));
    let ReviewStatus::Generation { generation } =
        reviews.review(ReviewAction::ReadGeneration, None)
    else {
        panic!("review generation")
    };
    let request = Request {
        predecessor: generation,
        request_id: Uuid::new_v4(),
    };
    let ReviewStatus::NamedProposal { presentation } = reviews.review_for_window(
        ReviewAction::ReviewNamedNew {
            request,
            display_name: "Synthetic applicant".into(),
        },
        Some(&location),
        Some(&config),
    ) else {
        panic!("eligible original named Review")
    };
    assert!(!config.join("applicant-enrollment").exists());
    assert!(matches!(
        reviews.confirm_named(&config, &location, Uuid::new_v4()),
        NamedEnrollmentResult::Held
    ));
    assert!(!config.join("applicant-enrollment").exists());
    let NamedEnrollmentResult::Confirmed {
        review_id, receipt, ..
    } = reviews.confirm_named(&config, &location, presentation.review_id)
    else {
        panic!("expected verified original settlement")
    };
    assert_eq!(review_id, presentation.review_id);
    let before = snapshot();
    let database = reserved_child(&config, &location).join("applicant-registry.sqlite3");
    let opened =
        rusqlite::Connection::open_with_flags(database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let (name, cue, operation, applicant, enrollment, selection): (
        String,
        String,
        Vec<u8>,
        Vec<u8>,
        Vec<u8>,
        Vec<u8>,
    ) = opened
        .query_row(
            "SELECT bindings.display_name, bindings.local_cue, receipt.operation,
                    receipt.applicant, receipt.enrollment, receipt.selection
             FROM applicant_bindings bindings
             JOIN applicant_receipts receipt ON receipt.applicant = bindings.applicant
             JOIN applicant_selection selection ON selection.applicant = receipt.applicant
                 AND selection.generation = receipt.selection",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        (name, cue),
        (presentation.display_name, presentation.workspace_code)
    );
    assert_eq!(operation.as_slice(), receipt.operation_id.as_bytes());
    assert_eq!(applicant.as_slice(), receipt.applicant_id.as_bytes());
    assert_eq!(
        enrollment.as_slice(),
        receipt.enrollment_generation.as_bytes()
    );
    assert_eq!(
        selection.as_slice(),
        receipt.selection_generation.as_bytes()
    );
    for sql in [
        "SELECT count(*) FROM applicant_bindings",
        "SELECT count(*) FROM applicant_selection",
        "SELECT count(*) FROM applicant_receipts",
        "SELECT count(*) FROM applicant_namespace_intents",
    ] {
        assert_eq!(
            opened
                .query_row(sql, [], |row| row.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    opened.close().unwrap();
    let replay = reviews.confirm_named(&config, &location, review_id);
    assert!(
        matches!(replay, NamedEnrollmentResult::Confirmed { receipt: same, .. } if same == receipt)
    );
    reviews.review(ReviewAction::Withdraw { request }, None);
    assert!(matches!(
        reviews.first_use_status(&config, &location),
        NamedEnrollmentResult::Original { review_id: same } if same == review_id
    ));
    assert!(matches!(
        reviews.check_named(&config, &location, review_id),
        NamedEnrollmentResult::Confirmed { receipt: same, .. } if same == receipt
    ));
    let fresh = ApplicantSetupReviews::default();
    assert!(matches!(
        fresh.first_use_status(&config, &location),
        NamedEnrollmentResult::Held
    ));
    assert!(matches!(
        fresh.check_named(&config, &location, review_id),
        NamedEnrollmentResult::Held
    ));
    assert_eq!(snapshot(), before);
    assert_eq!(
        fs::read(location.join("old-saved-item")).unwrap(),
        b"synthetic existing saved item"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn named_first_use_withdrawal_between_leaves_holds_the_original_preparation() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let ReviewStatus::Generation { generation } =
        reviews.review(ReviewAction::ReadGeneration, None)
    else {
        panic!("review generation")
    };
    let request = Request {
        predecessor: generation,
        request_id: Uuid::new_v4(),
    };
    let ReviewStatus::NamedProposal { presentation } = reviews.review_for_window(
        ReviewAction::ReviewNamedNew {
            request,
            display_name: "Synthetic applicant".into(),
        },
        Some(&location),
        Some(&config),
    ) else {
        panic!("eligible original named Review")
    };
    let review_id = presentation.review_id;
    std::thread::scope(|scope| {
        let (entered, waiting) = std::sync::mpsc::channel();
        let (resume, next) = std::sync::mpsc::channel();
        let (config_ref, location_ref, reviews_ref) = (&config, &location, &reviews);
        let confirm = scope.spawn(move || {
            reviews_ref.confirm_named_observed(config_ref, location_ref, review_id, |cut| {
                if cut == Cut::BeforeJournalEffect {
                    entered.send(()).unwrap();
                    next.recv_timeout(std::time::Duration::from_secs(5))
                        .unwrap();
                }
            })
        });
        waiting
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        assert!(matches!(
            reviews.confirm_named(&config, &location, review_id),
            NamedEnrollmentResult::Pending { review_id: same } if same == review_id
        ));
        assert!(matches!(
            reviews.confirm_named(&config, &location, Uuid::new_v4()),
            NamedEnrollmentResult::Held
        ));
        reviews.review(ReviewAction::Withdraw { request }, None);
        resume.send(()).unwrap();
        assert!(matches!(
            confirm.join().unwrap(),
            NamedEnrollmentResult::Held
        ));
    });
    let workspace = reserved_child(&config, &location);
    assert_eq!(
        fs::metadata(workspace.join("applicant-registry.sqlite3"))
            .unwrap()
            .len(),
        0
    );
    assert!(
        !workspace
            .join("applicant-registry.sqlite3-journal")
            .exists()
    );
    let control = original_bytes(&config);
    assert!(matches!(
        reviews.check_named(&config, &location, review_id),
        NamedEnrollmentResult::Unfinished { review_id: same } if same == review_id
    ));
    assert_eq!(original_bytes(&config), control);
}

#[test]
#[ignore = "needs an isolated account"]
fn named_confirmation_prepares_only_its_original_empty_registry_pair() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, named) = begin_named(&reviews, &location);
    let mut locked_cuts = Vec::new();
    let prepared = reviews
        .with_named_applicant_confirmation(&location, named.review_id, |held| {
            let pair = held.prepare_original_registry_observed(&config, &location, |point| {
                if matches!(point, Cut::BeforeRegistryEffect | Cut::PairDurable) {
                    let competing = fs::File::open(
                        config.join("applicant-enrollment/applicant-preparation.log"),
                    )
                    .unwrap();
                    assert_ne!(
                        unsafe {
                            libc::flock(competing.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB)
                        },
                        0
                    );
                    assert_eq!(
                        std::io::Error::last_os_error().kind(),
                        std::io::ErrorKind::WouldBlock
                    );
                    locked_cuts.push(point);
                }
            });
            assert_eq!(pair.unwrap(), PreparationStatus::OriginalPairCreated);
            assert!(held.prepare_original_registry(&config, &location).is_err());
            held.reviewed().clone()
        })
        .unwrap();
    assert_eq!(locked_cuts, [Cut::BeforeRegistryEffect, Cut::PairDurable]);
    assert_original_named_pair(&config, &location);
    let persisted: serde_json::Value = serde_json::from_slice(&original_bytes(&config).0).unwrap();
    assert_eq!(
        persisted["reviewed"],
        serde_json::to_value(&prepared).unwrap()
    );
    let original = original_bytes(&config);
    let (_, later) = begin_named(&reviews, &location);
    assert!(matches!(
        reviews.with_named_applicant_confirmation(&location, later.review_id, |held| held
            .prepare_original_registry(&config, &location)),
        Some(Err(_))
    ));
    assert_eq!(original_bytes(&config), original);
    assert_original_named_pair(&config, &location);
}

#[test]
#[ignore = "needs an isolated account"]
fn named_confirmation_binds_the_original_registry_to_its_frozen_applicant() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, named) = begin_named(&reviews, &location);
    let receipt = reviews
        .with_named_applicant_confirmation(&location, named.review_id, |held| {
            let receipt = held.enroll_original_registry(&config, &location).unwrap();
            assert_eq!(receipt.operation_id.as_bytes(), &held.reviewed().operation);
            assert_eq!(receipt.applicant_id.as_bytes(), &held.reviewed().applicant);
            assert!(held.enroll_original_registry(&config, &location).is_err());
            receipt
        })
        .unwrap();

    let workspace = reserved_child(&config, &location);
    let main = workspace.join("applicant-registry.sqlite3");
    let journal = workspace.join("applicant-registry.sqlite3-journal");
    let before = (fs::read(&main).unwrap(), fs::read(&journal).unwrap());
    assert_eq!(&before.1[..28], &[0; 28]);
    let connection =
        rusqlite::Connection::open_with_flags(&main, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let frozen: (String, String, Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>) = connection
        .query_row(
            "SELECT bindings.display_name, bindings.local_cue, receipt.operation,
                receipt.applicant, receipt.enrollment, receipt.selection
         FROM applicant_bindings bindings
         JOIN applicant_receipts receipt ON receipt.applicant = bindings.applicant
         JOIN applicant_selection selection ON selection.applicant = receipt.applicant
             AND selection.generation = receipt.selection",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(
        frozen,
        (
            named.display_name,
            named.workspace_code,
            receipt.operation_id.as_bytes().to_vec(),
            receipt.applicant_id.as_bytes().to_vec(),
            receipt.enrollment_generation.as_bytes().to_vec(),
            receipt.selection_generation.as_bytes().to_vec(),
        )
    );
    for sql in [
        "SELECT count(*) FROM applicant_bindings",
        "SELECT count(*) FROM applicant_selection",
        "SELECT count(*) FROM applicant_receipts",
        "SELECT count(*) FROM applicant_namespace_intents",
    ] {
        assert_eq!(
            connection
                .query_row(sql, [], |row| row.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
    connection.close().unwrap();
    assert_eq!(
        (fs::read(main).unwrap(), fs::read(journal).unwrap()),
        before
    );
    let directories: Vec<_> = fs::read_dir(workspace)
        .unwrap()
        .filter_map(|entry| {
            let entry = entry.unwrap();
            entry.file_type().unwrap().is_dir().then(|| entry.path())
        })
        .collect();
    assert_eq!(directories.len(), 1);
    ObjectWitness::original(&fs::File::open(&directories[0]).unwrap(), true).unwrap();
    assert_eq!(fs::read_dir(&directories[0]).unwrap().count(), 0);
    assert_eq!(original_events(&config).len(), 8);
    assert_eq!(
        fs::read(location.join("old-saved-item")).unwrap(),
        b"synthetic existing saved item"
    );
}

fn refuse_restored_prewrite_bytes(leaf: &str) {
    use std::io::Write;

    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, named) = begin_named(&reviews, &location);
    let result = reviews.with_named_applicant_confirmation(&location, named.review_id, |held| {
        held.enroll_original_registry_observed(&config, &location, |point| {
            if point == Cut::PairDurable {
                let path = reserved_child(&config, &location).join(leaf);
                let mut file = fs::OpenOptions::new().write(true).open(path).unwrap();
                file.write_all(b"temporary prior content").unwrap();
                file.set_len(0).unwrap();
                file.sync_all().unwrap();
            }
        })
    });
    assert!(matches!(result, Some(Err(_))));
    assert_original_named_pair(&config, &location);
}

#[test]
#[ignore = "needs an isolated account"]
fn named_enrollment_withholds_initialization_after_main_content_is_changed_and_restored() {
    refuse_restored_prewrite_bytes("applicant-registry.sqlite3");
}

#[test]
#[ignore = "needs an isolated account"]
fn named_enrollment_withholds_initialization_after_journal_content_is_changed_and_restored() {
    refuse_restored_prewrite_bytes("applicant-registry.sqlite3-journal");
}

#[test]
#[ignore = "needs an isolated account"]
fn named_enrollment_rejects_a_valid_frame_for_a_different_registry_reservation() {
    use std::os::unix::fs::FileExt;

    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, named) = begin_named(&reviews, &location);
    let result = reviews.with_named_applicant_confirmation(&location, named.review_id, |held| {
        held.enroll_original_registry_observed(&config, &location, |point| {
            if point != Cut::PairDurable {
                return;
            }
            let path = config.join("applicant-enrollment/applicant-preparation.log");
            let mut original = fs::read(&path).unwrap();
            let mut start = 0;
            for _ in 0..3 {
                let length = u32::from_le_bytes(original[start..start + 4].try_into().unwrap());
                start += 36 + length as usize;
            }
            let length =
                u32::from_le_bytes(original[start..start + 4].try_into().unwrap()) as usize;
            let payload = &mut original[start + 36..start + 36 + length];
            let marker = b"\"intent_digest\":[";
            let digit_start = payload
                .windows(marker.len())
                .position(|field| field == marker)
                .unwrap()
                + marker.len();
            let digit_end = digit_start
                + payload[digit_start..]
                    .iter()
                    .position(|byte| *byte == b',')
                    .unwrap();
            let digit = &mut payload[digit_end - 1];
            *digit = if *digit == b'0' { b'1' } else { b'0' };
            let new_digest = Sha256::digest(payload);
            original[start + 4..start + 36].copy_from_slice(&new_digest);
            let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
            file.write_all_at(
                &original[start + 4..start + 36 + length],
                (start + 4) as u64,
            )
            .unwrap();
            file.sync_all().unwrap();
            let changed = original_events(&config);
            assert_ne!(changed[0]["reviewed"], changed[3]["reviewed"]);
        })
    });
    assert!(matches!(result, Some(Err(_))));
    let workspace = reserved_child(&config, &location);
    assert_eq!(fs::read_dir(&workspace).unwrap().count(), 2);
    for leaf in [
        "applicant-registry.sqlite3",
        "applicant-registry.sqlite3-journal",
    ] {
        assert_eq!(fs::metadata(workspace.join(leaf)).unwrap().len(), 0);
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn admitted_named_pair_finishes_before_a_waiting_withdrawal_without_releasing_its_reply() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (withdrawn, obsolete) = begin_named(&reviews, &location);
    reviews.review(ReviewAction::Withdraw { request: withdrawn }, None);
    assert!(
        reviews
            .with_named_applicant_confirmation(&location, obsolete.review_id, |held| {
                held.prepare_original_registry(&config, &location)
            })
            .is_none()
    );
    assert!(!config.exists());

    let (request, named) = begin_named(&reviews, &location);
    let result = Cell::new(None);
    std::thread::scope(|scope| {
        let reply = reviews.with_named_applicant_confirmation(&location, named.review_id, |held| {
            scope.spawn(|| {
                assert_eq!(
                    reviews.review(ReviewAction::Withdraw { request }, None),
                    ReviewStatus::Withdrawn
                );
            });
            wait_for_withdrawal_to_reach_consent(&reviews);
            result.set(Some(
                held.prepare_original_registry(&config, &location).unwrap(),
            ));
        });
        assert_eq!(reply, None);
    });
    assert_eq!(result.get(), Some(PreparationStatus::OriginalPairCreated));
    assert_original_named_pair(&config, &location);
}

#[test]
#[ignore = "needs an isolated account"]
fn named_pair_interruption_after_workspace_reservation_stays_held_on_the_original() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, named) = begin_named(&reviews, &location);
    let reached = Cell::new(false);
    let response = reviews.with_named_applicant_confirmation(&location, named.review_id, |held| {
        let result = held.prepare_original_registry_observed(&config, &location, |point| {
            if point == Cut::BeforeRegistryEffect {
                reached.set(true);
                let path = reserved_child(&config, &location);
                let moved = path.with_file_name("moved-registry-original");
                fs::rename(&path, &moved).unwrap();
                fs::rename(&moved, &path).unwrap();
            }
        });
        assert!(result.is_err());
    });
    assert!(reached.get());
    assert_eq!(response, None);
    let original = original_bytes(&config);
    let events = original_events(&config);
    let names: Vec<_> = events
        .iter()
        .map(|event| event["event"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "workspace_reserved",
            "creating_workspace",
            "workspace_durable",
            "reserved"
        ]
    );
    let child = reserved_child(&config, &location);
    assert_eq!(fs::read_dir(child).unwrap().count(), 0);
    let (_, later) = begin_named(&reviews, &location);
    assert!(matches!(
        reviews.with_named_applicant_confirmation(&location, later.review_id, |held| held
            .prepare_original_registry(&config, &location)),
        Some(Err(_))
    ));
    assert_eq!(original_bytes(&config), original);
    assert_eq!(fs::read_dir(location).unwrap().count(), 2);
}

#[test]
#[ignore = "needs an isolated account"]
fn deliberate_named_confirmation_lends_the_original_frozen_presentation_once() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (a_request, a) = begin_named(&reviews, &location);
    let (_, b) = begin_named(&reviews, &location);
    assert_eq!(a.display_name, b.display_name);
    assert_ne!(a.workspace_code, b.workspace_code);
    assert_ne!(a.review_id, b.review_id);
    for wrong in [
        Uuid::nil(),
        Uuid::new_v4(),
        a.review_id,
        a_request.request_id,
    ] {
        assert_eq!(
            reviews
                .with_named_applicant_confirmation(&location, wrong, |_| panic!("crossed Review")),
            None::<()>
        );
    }
    assert_eq!(
        reviews
            .with_named_applicant_confirmation(&config, b.review_id, |_| panic!("wrong workspace")),
        None::<()>
    );
    let expected = reviews
        .0
        .lock()
        .unwrap()
        .proposal
        .as_ref()
        .unwrap()
        .intent
        .original
        .clone();
    let admitted = reviews.with_named_applicant_confirmation(&location, b.review_id, |held| {
        assert!(held.is_current());
        assert_eq!(held.presentation(), &b);
        assert_eq!(held.reviewed(), &expected);
        assert_eq!(
            held.workspace().original_identity(),
            ReviewWorkspace::open(&location)
                .unwrap()
                .original_identity()
        );
        held.reviewed().operation
    });
    assert_eq!(admitted, Some(expected.operation));
    assert_eq!(
        reviews.with_named_applicant_confirmation(&location, b.review_id, |_| panic!(
            "duplicate Confirm"
        )),
        None::<()>
    );
    let (request, withdrawn) = begin_named(&reviews, &location);
    assert_eq!(
        reviews.review(ReviewAction::Withdraw { request }, None),
        ReviewStatus::Withdrawn
    );
    assert_eq!(
        reviews.with_named_applicant_confirmation(&location, withdrawn.review_id, |_| panic!(
            "withdrawn Review"
        )),
        None::<()>
    );
    assert!(!config.exists());
    assert_eq!(fs::read_dir(location).unwrap().count(), 1);
}

#[test]
#[ignore = "needs an isolated account"]
fn named_confirmation_orders_withdrawal_after_admission_and_withholds_the_retired_reply() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (request, named) = begin_named(&reviews, &location);
    let entered = std::cell::Cell::new(false);
    std::thread::scope(|scope| {
        let response =
            reviews.with_named_applicant_confirmation(&location, named.review_id, |held| {
                entered.set(true);
                scope.spawn(|| {
                    assert_eq!(
                        reviews.review(ReviewAction::Withdraw { request }, None),
                        ReviewStatus::Withdrawn
                    );
                });
                // Withdrawal takes the proposal mutex before waiting for this consent.
                wait_for_withdrawal_to_reach_consent(&reviews);
                assert!(held.is_current());
                held.reviewed().operation
            });
        assert_eq!(response, None);
    });
    assert!(entered.get());
    assert_eq!(
        reviews.with_named_applicant_confirmation(&location, named.review_id, |_| panic!(
            "retired Review"
        )),
        None::<()>
    );
    assert!(!config.exists());
    assert_eq!(fs::read_dir(location).unwrap().count(), 1);
}

#[test]
#[ignore = "needs an isolated account"]
fn named_confirmation_refuses_a_substituted_and_restored_workspace() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, named) = begin_named(&reviews, &location);
    let original = location.with_file_name("held-original-workspace");
    fs::rename(&location, &original).unwrap();
    fs::create_dir(&location).unwrap();
    assert_eq!(
        reviews.with_named_applicant_confirmation(&location, named.review_id, |_| panic!(
            "copied workspace"
        )),
        None::<()>
    );
    fs::remove_dir(&location).unwrap();
    fs::rename(&original, &location).unwrap();
    assert_eq!(
        reviews.with_named_applicant_confirmation(&location, named.review_id, |_| panic!(
            "restored workspace"
        )),
        None::<()>
    );
    let (_, current) = begin_named(&reviews, &location);
    let response =
        reviews.with_named_applicant_confirmation(&location, current.review_id, |held| {
            assert!(held.is_current());
            fs::rename(&location, &original).unwrap();
            fs::create_dir(&location).unwrap();
            assert!(!held.is_current());
            fs::remove_dir(&location).unwrap();
            fs::rename(&original, &location).unwrap();
            assert!(!held.is_current());
            held.reviewed().operation
        });
    assert_eq!(response, None);
    let (_, restored) = begin_named(&reviews, &location);
    assert_eq!(
        reviews.with_named_applicant_confirmation(&location, restored.review_id, |held| held
            .is_current()),
        Some(true)
    );
    assert!(!config.exists());
    assert_eq!(fs::read_dir(location).unwrap().count(), 1);
}

#[test]
#[ignore = "needs an isolated account"]
fn named_review_is_distinct_and_cannot_prepare_even_with_internal_references() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let make_request = || Request {
        predecessor: reviews.0.lock().unwrap().generation,
        request_id: Uuid::new_v4(),
    };
    let named = |request, display_name: &str| {
        reviews.review(
            ReviewAction::ReviewNamedNew {
                request,
                display_name: display_name.into(),
            },
            Some(&location),
        )
    };
    let original = make_request();
    let ReviewStatus::NamedProposal { presentation: a } = named(original, "  Amélie Sàndor  ")
    else {
        panic!("named Review requires the held ordinary workspace");
    };
    assert_eq!(a.display_name, "Amélie Sàndor");
    assert_eq!(
        named(original, "Amélie Sàndor"),
        ReviewStatus::NamedProposal {
            presentation: a.clone()
        }
    );
    assert_eq!(named(original, "Another name"), ReviewStatus::Unavailable);
    assert_eq!(
        reviews.review(
            ReviewAction::ReviewDistinctNew { request: original },
            Some(&location)
        ),
        ReviewStatus::Unavailable
    );
    let (operation, generation, recovery) = {
        let current = reviews.0.lock().unwrap();
        let proposal = current.proposal.as_ref().unwrap();
        (
            proposal.operation,
            current.generation,
            proposal.intent.recovery,
        )
    };
    let owner = AccountControlOwner {
        app_config: config.clone(),
        reviews: Arc::new(reviews.clone()),
    };
    for (operation, context, action) in [
        (
            *a.review_id.as_bytes(),
            *generation.as_bytes(),
            Action::Confirm,
        ),
        (
            *operation.as_bytes(),
            *generation.as_bytes(),
            Action::Confirm,
        ),
        (*operation.as_bytes(), recovery, Action::Continue),
        (*operation.as_bytes(), recovery, Action::Check),
    ] {
        assert_eq!(
            linux::apply(&owner, &location, operation, context, action),
            PreparationStatus::Unconfirmed
        );
    }
    let wire = serde_json::to_value(ReviewStatus::NamedProposal {
        presentation: a.clone(),
    })
    .unwrap();
    assert_eq!(wire.as_object().unwrap().len(), 2);
    assert_eq!(wire["presentation"].as_object().unwrap().len(), 3);
    assert!(wire["presentation"].get("operation").is_none());
    assert!(wire["presentation"].get("generation").is_none());
    assert!(wire["presentation"].get("workspacePath").is_none());
    let ReviewStatus::NamedProposal { presentation: b } = named(make_request(), "Amélie Sàndor")
    else {
        panic!("a new explicit Review with the same name is a distinct proposal");
    };
    assert_ne!(a.review_id, b.review_id);
    assert_ne!(a.workspace_code, b.workspace_code);
    assert_eq!(named(original, "Amélie Sàndor"), ReviewStatus::Unavailable);
    reviews.page_replaced();
    assert!(!config.exists());
    assert_eq!(fs::read_dir(location).unwrap().count(), 1);
}

#[test]
#[ignore = "needs an isolated account"]
fn real_account_review_and_withdrawal_leave_the_isolated_application_untouched() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (request, operation, generation) = begin(&reviews, &location);
    let guard = reviews
        .hold(
            &location,
            *operation.as_bytes(),
            *generation.as_bytes(),
            Action::Confirm,
        )
        .unwrap();
    assert_eq!(
        guard.workspace_witness(),
        ReviewWorkspace::open(&location)
            .unwrap()
            .original_identity()
    );
    assert!(guard.requires_new_registry_workspace());
    assert!(guard.current_for_release());
    drop(guard);
    let status = reviews.review(ReviewAction::ReviewDistinctNew { request }, Some(&location));
    assert_eq!(
        status,
        ReviewStatus::Proposed {
            operation,
            generation
        }
    );
    assert_eq!(
        reviews.review(ReviewAction::Withdraw { request }, None),
        ReviewStatus::Withdrawn
    );
    let owner = AccountControlOwner {
        app_config: config.clone(),
        reviews: Arc::new(reviews),
    };
    assert_eq!(
        linux::apply(
            &owner,
            &location,
            *operation.as_bytes(),
            *generation.as_bytes(),
            Action::Confirm
        ),
        PreparationStatus::Unconfirmed
    );
    assert!(!config.exists());
    assert_eq!(fs::read_dir(location).unwrap().count(), 1);
}

#[test]
#[ignore = "needs an isolated account"]
fn the_confirmed_person_prepares_only_the_original_child_and_two_empty_files() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_request, operation, generation) = begin(&reviews, &location);
    let owner = AccountControlOwner {
        app_config: config.clone(),
        reviews: Arc::new(reviews.clone()),
    };
    let native = reviews
        .hold(
            &location,
            *operation.as_bytes(),
            *generation.as_bytes(),
            Action::Confirm,
        )
        .unwrap();
    let recovery = native.recovery_context();
    let proposed = native.reviewed().applicant;
    drop(native);
    assert_eq!(
        linux::apply(
            &owner,
            &location,
            *operation.as_bytes(),
            *generation.as_bytes(),
            Action::Check
        ),
        PreparationStatus::Unconfirmed
    );
    assert_eq!(
        linux::apply(
            &owner,
            &location,
            *operation.as_bytes(),
            recovery,
            Action::Check
        ),
        PreparationStatus::Unconfirmed
    );
    assert!(!config.exists());
    assert_eq!(
        linux::apply(
            &owner,
            &location,
            *operation.as_bytes(),
            *generation.as_bytes(),
            Action::Confirm
        ),
        PreparationStatus::OriginalReserved
    );
    let original = original_bytes(&config);
    let data: serde_json::Value = serde_json::from_slice(&original.0).unwrap();
    assert_eq!(data["reviewed"]["applicant"], serde_json::json!(proposed));
    assert_eq!(data["origin"]["principal"], unsafe { libc::geteuid() });
    assert_eq!(data["version"], 2);
    assert!(data["child_reservation"].is_array());
    assert_eq!(
        linux::apply(
            &owner,
            &location,
            *operation.as_bytes(),
            *generation.as_bytes(),
            Action::Confirm
        ),
        PreparationStatus::OriginalReserved
    );
    assert_eq!(
        linux::apply(
            &owner,
            &location,
            *operation.as_bytes(),
            recovery,
            Action::Continue
        ),
        PreparationStatus::OriginalPairCreated
    );
    assert_eq!(
        linux::apply(
            &owner,
            &location,
            *operation.as_bytes(),
            recovery,
            Action::Check
        ),
        PreparationStatus::OriginalPairCreated
    );
    let child = reserved_child(&config, &location);
    for name in [
        "applicant-registry.sqlite3",
        "applicant-registry.sqlite3-journal",
    ] {
        let item = File::open(child.join(name)).unwrap();
        assert_eq!(item.metadata().unwrap().len(), 0);
        linux::ObjectWitness::original(&item, false).unwrap();
    }
    let complete = original_bytes(&config);
    assert_eq!(complete.0, original.0);
    assert_ne!(complete.1, original.1);
    run_cold_owner(&location, &config, operation, recovery);
    assert_eq!(original_bytes(&config), complete);
    assert_eq!(fs::read_dir(&location).unwrap().count(), 2);
    assert_eq!(
        fs::read(location.join("old-saved-item")).unwrap(),
        b"synthetic existing saved item"
    );
}

#[test]
#[ignore = "started by an account test on its isolated account"]
fn a_fresh_native_owner_cannot_recover_the_previous_person_from_account_or_directory_alone() {
    let op = env::var_os("KAREERO_PREVIOUS_REVIEW_OPERATION").expect("started by its parent test");
    let (location, config) = isolated_application_paths();
    let original = original_bytes(&config);
    let reviews = ApplicantSetupReviews::default();
    let owner = AccountControlOwner {
        app_config: config.clone(),
        reviews: Arc::new(reviews.clone()),
    };
    let op = Uuid::parse_str(op.to_str().unwrap()).unwrap();
    let recovery = Uuid::parse_str(&env::var("KAREERO_PREVIOUS_REVIEW_RECOVERY").unwrap()).unwrap();
    assert_eq!(
        linux::apply(
            &owner,
            &location,
            *op.as_bytes(),
            *recovery.as_bytes(),
            Action::Check
        ),
        PreparationStatus::Unconfirmed
    );
    let (_, fresh, fresh_review) = begin(&reviews, &location);
    assert_eq!(
        linux::apply(
            &owner,
            &location,
            *fresh.as_bytes(),
            *fresh_review.as_bytes(),
            Action::Confirm
        ),
        PreparationStatus::Unconfirmed
    );
    assert_eq!(original_bytes(&config), original);
    assert_eq!(fs::read_dir(location).unwrap().count(), 2);
}
fn reserved_child(config: &Path, app: &Path) -> PathBuf {
    let receipt: serde_json::Value = serde_json::from_slice(&original_bytes(config).0).unwrap();
    let id: [u8; 16] = serde_json::from_value(receipt["child_reservation"].clone()).unwrap();
    app.join(format!(
        "applicant-registry-{}",
        Uuid::from_bytes(id).simple()
    ))
}

fn original_events(config: &Path) -> Vec<serde_json::Value> {
    let (_, log) = original_bytes(config);
    let mut bytes = log.as_slice();
    let mut events = vec![];
    while !bytes.is_empty() {
        let size = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        let payload = &bytes[36..36 + size];
        assert_eq!(&bytes[4..36], &Sha256::digest(payload)[..]);
        events.push(serde_json::from_slice(payload).unwrap());
        bytes = &bytes[36 + size..];
    }
    events
}

fn run_cold_owner(location: &Path, config: &Path, operation: Uuid, recovery: [u8; 16]) {
    let original = original_bytes(config);
    let test = concat!(
        module_path!(),
        "::a_fresh_native_owner_cannot_recover_the_previous_person_from_account_or_directory_alone"
    );
    let result = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            test.split_once("::").unwrap().1,
            "--ignored",
            "--test-threads=1",
        ])
        .env("KAREERO_PREVIOUS_REVIEW_OPERATION", operation.to_string())
        .env(
            "KAREERO_PREVIOUS_REVIEW_RECOVERY",
            Uuid::from_bytes(recovery).to_string(),
        )
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
    assert_eq!(original_bytes(config), original);
    assert_eq!(fs::read_dir(location).unwrap().count(), 2);
}

#[derive(Copy, Clone)]
enum Change {
    Withdraw,
    Move,
}
fn check_registry_order(admitted_first: bool, change: Change) {
    use linux::Cut;
    use std::os::unix::fs::PermissionsExt;
    let (app, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (request, operation, generation) = begin(&reviews, &app);
    let owner = AccountControlOwner {
        app_config: config.clone(),
        reviews: Arc::new(reviews.clone()),
    };
    let operation_bytes = *operation.as_bytes();
    let recovery = reviews
        .hold(
            &app,
            operation_bytes,
            *generation.as_bytes(),
            Action::Confirm,
        )
        .unwrap()
        .recovery_context();
    assert_eq!(
        linux::apply(
            &owner,
            &app,
            operation_bytes,
            *generation.as_bytes(),
            Action::Confirm
        ),
        PreparationStatus::OriginalReserved
    );
    let before = original_events(&config);
    assert_eq!(before.len(), 4);
    let child = reserved_child(&config, &app);
    let original_child = File::open(&child).unwrap();
    let child_witness = ObjectWitness::original(&original_child, true).unwrap();
    let standby = app.with_file_name("comparison-copy");
    let archived = app.with_file_name("archived-original");
    if matches!(change, Change::Move) {
        for directory in [&standby, &standby.join(child.file_name().unwrap())] {
            fs::create_dir(directory).unwrap();
            fs::set_permissions(directory, fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::copy(app.join("old-saved-item"), standby.join("old-saved-item")).unwrap();
    }
    let cut = if admitted_first {
        Cut::RegistryStarted
    } else {
        Cut::BeforeRegistryEffect
    };
    let mut observed = false;
    let result = owner.compare_registry_effect(&app, operation_bytes, recovery, |point| {
        if point != cut {
            return;
        }
        assert!(!observed);
        observed = true;
        match change {
            Change::Withdraw => assert_eq!(
                reviews.review(ReviewAction::Withdraw { request }, None),
                ReviewStatus::Withdrawn
            ),
            Change::Move => {
                // A separate ordinary process archives a task-owned fixture
                // and puts its prepared, byte-equal copy at the old location.
                let test = concat!(
                    module_path!(),
                    "::archive_the_original_synthetic_workspace_and_present_its_copy"
                );
                let result = Command::new(env::current_exe().unwrap())
                    .args([
                        "--exact",
                        test.split_once("::").unwrap().1,
                        "--ignored",
                        "--test-threads=1",
                    ])
                    .env("KAREERO_ARCHIVE_SYNTHETIC_WORKSPACE", "yes")
                    .output()
                    .unwrap();
                assert!(
                    result.status.success(),
                    "{}{}",
                    String::from_utf8_lossy(&result.stdout),
                    String::from_utf8_lossy(&result.stderr)
                );
                assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
                if !admitted_first {
                    fs::rename(&app, &standby).unwrap();
                    fs::rename(&archived, &app).unwrap();
                }
            }
        }
    });
    assert!(observed);
    assert_eq!(result, PreparationStatus::Unconfirmed);
    if matches!(change, Change::Move) {
        if admitted_first {
            assert!(
                fs::read_dir(app.join(child.file_name().unwrap()))
                    .unwrap()
                    .next()
                    .is_none()
            );
            fs::rename(&app, &standby).unwrap();
            fs::rename(&archived, &app).unwrap();
        }
        assert!(
            fs::read_dir(standby.join(child.file_name().unwrap()))
                .unwrap()
                .next()
                .is_none()
        );
    }
    assert_eq!(
        ObjectWitness::original(&File::open(&child).unwrap(), true).unwrap(),
        child_witness
    );
    assert!(!child.join("applicant-registry.sqlite3-journal").exists());
    let events = original_events(&config);
    if admitted_first {
        let original_file = File::open(child.join("applicant-registry.sqlite3")).unwrap();
        assert_eq!(original_file.metadata().unwrap().len(), 0);
        let identity = ObjectWitness::original(&original_file, false).unwrap();
        assert_eq!(&events[..4], before.as_slice());
        assert_eq!(events[4]["event"], "creating_registry");
        assert_eq!(events[5]["event"], "registry_durable");
        assert_eq!(
            events[5]["original"],
            serde_json::to_value(identity).unwrap()
        );
        assert_eq!(events.len(), 6);
    } else {
        assert_eq!(events, before);
        assert!(fs::read_dir(&child).unwrap().next().is_none());
    }
    assert_eq!(
        linux::apply(&owner, &app, operation_bytes, recovery, Action::Continue),
        PreparationStatus::Unconfirmed
    );
    run_cold_owner(&app, &config, operation, recovery);
    assert_eq!(original_events(&config), events);
}

#[test]
#[ignore = "started by an account test on its isolated account"]
fn archive_the_original_synthetic_workspace_and_present_its_copy() {
    assert_eq!(
        env::var("KAREERO_ARCHIVE_SYNTHETIC_WORKSPACE").as_deref(),
        Ok("yes"),
        "started by its parent test"
    );
    let (app, _) = isolated_application_paths();
    fs::rename(&app, app.with_file_name("archived-original")).unwrap();
    fs::rename(app.with_file_name("comparison-copy"), &app).unwrap();
}
#[test]
#[ignore = "needs an isolated account"]
fn moving_and_restoring_the_workspace_before_registry_admission_preserves_the_reservation() {
    check_registry_order(false, Change::Move);
}
#[test]
#[ignore = "needs an isolated account"]
fn moving_the_workspace_after_registry_admission_attributes_only_the_original_file() {
    check_registry_order(true, Change::Move);
}
#[test]
#[ignore = "needs an isolated account"]
fn withdrawing_the_person_before_registry_admission_leaves_the_original_child_empty() {
    check_registry_order(false, Change::Withdraw);
}
#[test]
#[ignore = "needs an isolated account"]
fn withdrawing_the_person_after_registry_admission_stops_the_journal() {
    check_registry_order(true, Change::Withdraw);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_cooperating_workspace_holder_stops_the_child_until_the_same_person_continues() {
    use std::os::fd::AsRawFd;
    let (app, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, operation, generation) = begin(&reviews, &app);
    let operation = *operation.as_bytes();
    let generation = *generation.as_bytes();
    let owner = AccountControlOwner {
        app_config: config.clone(),
        reviews: Arc::new(reviews.clone()),
    };
    let recovery = reviews
        .hold(&app, operation, generation, Action::Confirm)
        .unwrap()
        .recovery_context();
    let other = File::open(&app).unwrap();
    assert_eq!(
        unsafe { libc::flock(other.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) },
        0
    );
    assert_eq!(
        linux::apply(&owner, &app, operation, generation, Action::Confirm),
        PreparationStatus::Unconfirmed
    );
    assert_eq!(original_events(&config).len(), 1);
    assert!(!reserved_child(&config, &app).exists());
    drop(other);
    assert_eq!(
        linux::apply(&owner, &app, operation, recovery, Action::Continue),
        PreparationStatus::OriginalReserved
    );
    assert_eq!(original_events(&config).len(), 4);
    assert!(
        fs::read_dir(reserved_child(&config, &app))
            .unwrap()
            .next()
            .is_none()
    );
}
#[test]
#[ignore = "started by an account test on its isolated account"]
fn stop_the_original_person_process_at_the_requested_registry_checkpoint() {
    let stage = env::var("KAREERO_REGISTRY_PROCESS_STOP").expect("started by its parent test");
    let (app, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, operation, generation) = begin(&reviews, &app);
    let owner = AccountControlOwner {
        app_config: config,
        reviews: Arc::new(reviews.clone()),
    };
    let recovery = reviews
        .hold(
            &app,
            *operation.as_bytes(),
            *generation.as_bytes(),
            Action::Confirm,
        )
        .unwrap()
        .recovery_context();
    fs::write(
        app.parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("interrupted-reference"),
        format!("{} {}", operation, Uuid::from_bytes(recovery)),
    )
    .unwrap();
    assert_eq!(
        linux::apply(
            &owner,
            &app,
            *operation.as_bytes(),
            *generation.as_bytes(),
            Action::Confirm
        ),
        PreparationStatus::OriginalReserved
    );
    let (cut, code) = match stage.as_str() {
        "started" => (linux::Cut::RegistryStarted, 71),
        "durable" => (linux::Cut::RegistryDurable, 72),
        _ => panic!("unknown test checkpoint"),
    };
    owner.compare_registry_effect(&app, *operation.as_bytes(), recovery, |point| {
        if point == cut {
            std::process::exit(code)
        }
    });
    panic!("the original process did not reach its checkpoint");
}

fn check_interrupted_person(stage: &str, code: i32) {
    let (app, config) = isolated_application_paths();
    let test = concat!(
        module_path!(),
        "::stop_the_original_person_process_at_the_requested_registry_checkpoint"
    );
    let result = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            test.split_once("::").unwrap().1,
            "--ignored",
            "--test-threads=1",
        ])
        .env("KAREERO_REGISTRY_PROCESS_STOP", stage)
        .output()
        .unwrap();
    assert_eq!(
        result.status.code(),
        Some(code),
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    let refs = fs::read_to_string(
        app.parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("interrupted-reference"),
    )
    .unwrap();
    let (operation, recovery) = refs.split_once(' ').unwrap();
    let child = reserved_child(&config, &app);
    let events = original_events(&config);
    assert!(events.len() == if stage == "started" { 5 } else { 6 });
    assert_eq!(events[4]["event"], "creating_registry");
    assert!(!child.join("applicant-registry.sqlite3-journal").exists());
    if stage == "durable" {
        let file = File::open(child.join("applicant-registry.sqlite3")).unwrap();
        assert_eq!(file.metadata().unwrap().len(), 0);
        assert_eq!(
            events[5]["original"],
            serde_json::to_value(ObjectWitness::original(&file, false).unwrap()).unwrap()
        );
    } else {
        assert!(fs::read_dir(&child).unwrap().next().is_none());
    }
    run_cold_owner(
        &app,
        &config,
        Uuid::parse_str(operation).unwrap(),
        *Uuid::parse_str(recovery).unwrap().as_bytes(),
    );
    assert_eq!(original_events(&config), events);
}

#[test]
#[ignore = "needs an isolated account"]
fn cold_start_preserves_the_original_registry_attempt_without_replacing_the_person() {
    check_interrupted_person("started", 71);
}
#[test]
#[ignore = "needs an isolated account"]
fn cold_start_preserves_the_original_durable_registry_without_authorizing_its_peer() {
    check_interrupted_person("durable", 72);
}

#[derive(Copy, Clone)]
enum JournalComparison {
    OriginalHeldThroughDurability,
    OriginalInUse,
    MonitorLostBefore,
    MonitorLostAfterCreate,
}
fn check_required_registry_at_journal(comparison: JournalComparison) {
    use linux::Cut;
    use std::{io::ErrorKind, os::fd::AsRawFd};
    let (app, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, operation, generation) = begin(&reviews, &app);
    let operation = *operation.as_bytes();
    let owner = AccountControlOwner {
        app_config: config.clone(),
        reviews: Arc::new(reviews.clone()),
    };
    let recovery = reviews
        .hold(&app, operation, *generation.as_bytes(), Action::Confirm)
        .unwrap()
        .recovery_context();
    assert_eq!(
        linux::apply(
            &owner,
            &app,
            operation,
            *generation.as_bytes(),
            Action::Confirm
        ),
        PreparationStatus::OriginalReserved
    );
    let child = reserved_child(&config, &app);
    let registry = child.join("applicant-registry.sqlite3");
    let journal = child.join("applicant-registry.sqlite3-journal");
    let mut observer: Option<File> = None;
    let mut checks = 0;
    let status = owner.compare_registry_effect(&app, operation, recovery, |point| {
        if point == Cut::BeforeJournalEffect {
            let original = File::open(&registry).unwrap();
            let events = original_events(&config);
            assert_eq!(events.len(), 6);
            assert_eq!(
                events[5]["original"],
                serde_json::to_value(ObjectWitness::original(&original, false).unwrap()).unwrap()
            );
            if matches!(comparison, JournalComparison::OriginalInUse) {
                assert_eq!(
                    unsafe { libc::flock(original.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) },
                    0
                );
            }
            observer = Some(original);
        }
        let remove_watch = matches!(comparison, JournalComparison::MonitorLostBefore)
            && point == Cut::BeforeJournalEffect
            || matches!(comparison, JournalComparison::MonitorLostAfterCreate)
                && point == Cut::JournalCreated;
        if remove_watch {
            let current = reviews.0.lock().unwrap();
            current
                .proposal
                .as_ref()
                .unwrap()
                .workspace
                .remove_original_watch(observer.as_ref().unwrap())
                .unwrap();
            checks += 1;
        }
        if matches!(comparison, JournalComparison::OriginalHeldThroughDurability)
            && matches!(
                point,
                Cut::JournalStarted | Cut::JournalCreated | Cut::PairDurable
            )
        {
            let original = observer.as_ref().unwrap();
            assert_eq!(
                unsafe { libc::flock(original.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) },
                -1
            );
            assert_eq!(
                std::io::Error::last_os_error().kind(),
                ErrorKind::WouldBlock
            );
            checks += 1;
        }
    });
    let observed = observer.unwrap();
    let registry_witness = ObjectWitness::original(&observed, false).unwrap();
    let events = original_events(&config);
    assert_eq!(
        events[5]["original"],
        serde_json::to_value(&registry_witness).unwrap()
    );
    assert_eq!(
        ObjectWitness::original(&File::open(&registry).unwrap(), false).unwrap(),
        registry_witness
    );
    match comparison {
        JournalComparison::OriginalHeldThroughDurability => {
            assert_eq!(status, PreparationStatus::OriginalPairCreated);
            assert_eq!(checks, 3);
            assert_eq!(events.len(), 8);
            let actual = File::open(&journal).unwrap();
            assert_eq!(
                events[7]["original"],
                serde_json::to_value(ObjectWitness::original(&actual, false).unwrap()).unwrap()
            );
            assert_eq!(
                unsafe { libc::flock(observed.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) },
                0
            );
        }
        JournalComparison::OriginalInUse => {
            assert_eq!(status, PreparationStatus::Unconfirmed);
            assert_eq!(events.len(), 6);
            assert!(!journal.exists());
            drop(observed);
            assert_eq!(
                linux::apply(&owner, &app, operation, recovery, Action::Continue),
                PreparationStatus::OriginalPairCreated
            );
        }
        JournalComparison::MonitorLostBefore | JournalComparison::MonitorLostAfterCreate => {
            assert_eq!(status, PreparationStatus::Unconfirmed);
            assert_eq!(checks, 1);
            if matches!(comparison, JournalComparison::MonitorLostBefore) {
                assert_eq!(events.len(), 6);
                assert!(!journal.exists());
            } else {
                assert_eq!(events.len(), 7);
                assert_eq!(events[6]["event"], "creating_journal");
                assert_eq!(fs::metadata(&journal).unwrap().len(), 0);
            }
            assert_eq!(
                linux::apply(&owner, &app, operation, recovery, Action::Continue),
                PreparationStatus::Unconfirmed
            );
            assert_eq!(original_events(&config), events);
        }
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn the_journal_holds_the_original_registry_at_start_creation_and_durable_record() {
    check_required_registry_at_journal(JournalComparison::OriginalHeldThroughDurability);
}
#[test]
#[ignore = "needs an isolated account"]
fn a_busy_original_registry_prevents_even_the_journal_start_until_the_same_person_continues() {
    check_required_registry_at_journal(JournalComparison::OriginalInUse);
}
#[test]
#[ignore = "needs an isolated account"]
fn losing_the_real_registry_watch_before_journal_admission_preserves_the_original() {
    check_required_registry_at_journal(JournalComparison::MonitorLostBefore);
}
#[test]
#[ignore = "needs an isolated account"]
fn losing_the_real_registry_watch_after_journal_creation_withholds_the_pair_record() {
    check_required_registry_at_journal(JournalComparison::MonitorLostAfterCreate);
}

mod fault_cases;
mod refused_confirmation;
mod settlement;
pub(crate) use settlement::local_letter_test_owner;
