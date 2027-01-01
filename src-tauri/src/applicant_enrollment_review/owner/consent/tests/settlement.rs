use super::*;
use crate::applicant_enrollment_commands::NamedCheckTarget;
use serde_json::{Value, to_value};
use std::io::Read;

const STAGED: &str = "applicant-settlement.pending";
const PUBLISHED: &str = "applicant-settlement";
const HEADER: &[u8] = b"kareero-applicant-settlement-v1\n";
const COMPLETION: &[u8] = b"kareero-settlement-complete-v1\n";

fn completed_body(path: &Path) -> Option<Value> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(8193)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 8192 {
        return None;
    }
    let frame = bytes.strip_prefix(HEADER)?;
    let size = u32::from_le_bytes(frame.get(..4)?.try_into().ok()?) as usize;
    let body = frame.get(4..4 + size)?;
    let digest = frame.get(4 + size..)?.strip_prefix(COMPLETION)?;
    if digest.len() != 32 || &Sha256::digest(&bytes[..bytes.len() - 32])[..] != digest {
        return None;
    }
    let value: Value = serde_json::from_slice(body).ok()?;
    let file = ObjectWitness::original(&File::open(path).ok()?, false).ok()?;
    let parent = ObjectWitness::original(&File::open(path.parent()?).ok()?, true).ok()?;
    (value["version"] == 1
        && value["kind"] == "enrollment"
        && value["outcome"] == "selected"
        && value["file"] == to_value(file).ok()?
        && value["parent"] == to_value(parent).ok()?)
    .then_some(value)
}

#[test]
#[ignore = "needs an isolated account"]
fn closed_named_enrollment_publishes_exact_independent_settlement_once() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = reviews.confirm_named(&config, &location, original.review_id)
    else {
        panic!("one closed enrollment must publish and verify settlement");
    };
    let control = config.join("applicant-enrollment");
    let record = control.join(PUBLISHED);
    let body = completed_body(&record).expect("exact complete original evidence");
    let (origin, preparation) = original_bytes(&config);
    assert_eq!(
        body["original_control_digest"],
        to_value(<[u8; 32]>::from(Sha256::digest(origin))).unwrap()
    );
    let bound = &body["enrollment"];
    assert_eq!(
        bound["preparation_digest"],
        to_value(<[u8; 32]>::from(Sha256::digest(preparation))).unwrap()
    );
    assert_eq!(bound["presentation"], to_value(original.review_id).unwrap());
    assert_eq!(bound["receipt"], to_value(&receipt).unwrap());
    let writing_child = Uuid::parse_str(bound["writing_child"].as_str().unwrap()).unwrap();
    let registry = reserved_child(&config, &location);
    let writing = registry.join(format!("applicant-writing-{}", writing_child.simple()));
    assert_eq!(
        bound["writing_original"],
        to_value(ObjectWitness::original(&File::open(writing).unwrap(), true).unwrap()).unwrap()
    );
    let before = fs::read(&record).unwrap();
    assert!(!String::from_utf8_lossy(&before).contains(&original.display_name));
    assert!(!control.join(STAGED).exists());
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    for result in [
        reviews.check_named(&config, &location, original.review_id),
        reviews.confirm_named(&config, &location, original.review_id),
    ] {
        assert!(matches!(result, NamedEnrollmentResult::Confirmed {
            receipt: same, restart_verified: true, .. } if same == receipt));
    }
    assert_eq!(fs::read(&record).unwrap(), before);
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

#[test]
#[ignore = "needs an isolated account"]
fn failed_settlement_publication_preserves_the_known_warm_result() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    let control = config.join("applicant-enrollment");
    let occupied = control.join(PUBLISHED);
    let result = reviews.confirm_named_observed(&config, &location, original.review_id, |cut| {
        if cut == Cut::BeforeSettlementStaging {
            fs::write(&occupied, b"synthetic occupied settlement leaf").unwrap();
        }
    });
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: false,
        ..
    } = result
    else {
        panic!("the closed original remains verified without restart evidence");
    };
    assert!(matches!(
        reviews.check_named(&config, &location, original.review_id),
        NamedEnrollmentResult::Confirmed { receipt: same, restart_verified: false, .. }
            if same == receipt
    ));
    assert_eq!(
        fs::read(occupied).unwrap(),
        b"synthetic occupied settlement leaf"
    );
    assert!(!control.join(STAGED).exists());
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

#[test]
#[ignore = "needs an isolated account"]
fn physical_settlement_copy_cannot_replace_the_original_evidence() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    assert!(matches!(
        reviews.confirm_named(&config, &location, original.review_id),
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    let control = config.join("applicant-enrollment");
    let record = control.join(PUBLISHED);
    let displaced = control.join("held-settlement");
    fs::rename(&record, &displaced).unwrap();
    fs::copy(&displaced, &record).unwrap();
    assert_eq!(fs::read(&displaced).unwrap(), fs::read(&record).unwrap());
    assert!(completed_body(&record).is_none());
    assert!(matches!(
        reviews.check_named(&config, &location, original.review_id),
        NamedEnrollmentResult::Confirmed {
            restart_verified: false,
            ..
        }
    ));
    fs::rename(&displaced, &record).unwrap();
    assert!(matches!(
        reviews.check_named(&config, &location, original.review_id),
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

#[test]
#[ignore = "needs an isolated account"]
fn incomplete_or_extended_settlement_frames_do_not_verify() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    assert!(matches!(
        reviews.confirm_named(&config, &location, original.review_id),
        NamedEnrollmentResult::Confirmed {
            restart_verified: true,
            ..
        }
    ));
    let record = config.join("applicant-enrollment").join(PUBLISHED);
    let length = fs::metadata(&record).unwrap().len();
    for changed in [length + 1, length - 1] {
        File::options()
            .write(true)
            .open(&record)
            .unwrap()
            .set_len(changed)
            .unwrap();
        assert!(completed_body(&record).is_none());
        assert!(matches!(
            reviews.check_named(&config, &location, original.review_id),
            NamedEnrollmentResult::Confirmed {
                restart_verified: false,
                ..
            }
        ));
        assert_eq!(fs::metadata(&record).unwrap().len(), changed);
    }
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

fn compare_withdrawal(cut: Cut, expected_leaf: Option<&str>, completed: bool) {
    let (location, config) = isolated_application_paths();
    let (reviews, review_id) = withdraw_during_named_confirmation(&location, &config, cut);
    let control = config.join("applicant-enrollment");
    assert_eq!(control.join(STAGED).exists(), expected_leaf == Some(STAGED));
    assert_eq!(
        control.join(PUBLISHED).exists(),
        expected_leaf == Some(PUBLISHED)
    );
    assert_eq!(
        completed_body(&control.join(PUBLISHED)).is_some(),
        completed
    );
    assert!(matches!(
        reviews.check_named(&config, &location, review_id),
        NamedEnrollmentResult::Confirmed { restart_verified, .. } if restart_verified == completed
    ));
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

#[test]
#[ignore = "needs an isolated account"]
fn withdrawal_before_staging_leaves_the_closed_original_without_evidence() {
    compare_withdrawal(Cut::BeforeSettlementStaging, None, false);
}

#[test]
#[ignore = "needs an isolated account"]
fn admitted_staging_finishes_without_publishing_after_withdrawal() {
    compare_withdrawal(Cut::SettlementStagingAdmitted, Some(STAGED), false);
}

#[test]
#[ignore = "needs an isolated account"]
fn withdrawal_before_publication_preserves_the_staged_body() {
    compare_withdrawal(Cut::SettlementStaged, Some(STAGED), false);
}

#[test]
#[ignore = "needs an isolated account"]
fn admitted_publication_finishes_without_completion_after_withdrawal() {
    compare_withdrawal(Cut::SettlementPublicationAdmitted, Some(PUBLISHED), false);
}

#[test]
#[ignore = "needs an isolated account"]
fn withdrawal_after_parent_sync_preserves_the_uncompleted_publication() {
    compare_withdrawal(Cut::SettlementParentSynced, Some(PUBLISHED), false);
}

#[test]
#[ignore = "needs an isolated account"]
fn admitted_completion_finishes_without_releasing_the_retired_response() {
    compare_withdrawal(Cut::SettlementCompletionAdmitted, Some(PUBLISHED), true);
}

#[test]
#[ignore = "launched by the separate settlement interruption cases"]
fn stop_after_the_requested_settlement_effect() {
    let (location, config) = isolated_application_paths();
    let checkpoint = env::var("KAREERO_SETTLEMENT_STOP").unwrap();
    let (point, exit) = match checkpoint.as_str() {
        "closed" => (Cut::BeforeSettlementStaging, 82),
        "staging" => (Cut::SettlementBodyWritten, 83),
        "renamed" => (Cut::SettlementNameVisible, 84),
        "completing" => (Cut::SettlementCompletionStarted, 85),
        "complete" => (Cut::SettlementComplete, 86),
        "digest-visible" => (Cut::SettlementCompletionVisible, 87),
        _ => panic!("unknown settlement checkpoint"),
    };
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    reviews.confirm_named_observed(&config, &location, original.review_id, |cut| {
        if cut == point {
            std::process::exit(exit);
        }
    });
    panic!("settlement did not reach the requested boundary");
}

fn interrupt(checkpoint: &str, code: i32) {
    let (_, module) = module_path!().split_once("::").unwrap();
    let status = Command::new(env::current_exe().unwrap())
        .arg(format!(
            "{module}::stop_after_the_requested_settlement_effect"
        ))
        .args(["--exact", "--ignored"])
        .env("KAREERO_SETTLEMENT_STOP", checkpoint)
        // The hosted check reads one test's report; the child's must not join it.
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(code));
}

fn compare_interruption(checkpoint: &str, code: i32, expected_leaf: Option<&str>, completed: bool) {
    let (location, config) = isolated_application_paths();
    interrupt(checkpoint, code);
    let control = config.join("applicant-enrollment");
    assert_eq!(control.join(STAGED).exists(), expected_leaf == Some(STAGED));
    assert_eq!(
        control.join(PUBLISHED).exists(),
        expected_leaf == Some(PUBLISHED)
    );
    assert_eq!(
        completed_body(&control.join(PUBLISHED)).is_some(),
        completed
    );
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    assert_eq!(
        fs::read(location.join("old-saved-item")).unwrap(),
        b"synthetic existing saved item"
    );
}

fn fresh_choice(
    reviews: &ApplicantSetupReviews,
    config: &Path,
    location: &Path,
) -> (Uuid, Uuid, String) {
    let available = reviews.returning(config, location, NamedCheckTarget::ReturnEligibility {});
    assert_eq!(
        to_value(&available).unwrap().as_object().unwrap().len(),
        2,
        "eligibility exposes only status and an opaque entry"
    );
    let NamedEnrollmentResult::ReturnAvailable { entry } = available else {
        panic!("the exact original must qualify");
    };
    assert!(matches!(
        reviews.returning(
            config,
            location,
            NamedCheckTarget::CheckReturn { choice: entry }
        ),
        NamedEnrollmentResult::Held
    ));
    let NamedEnrollmentResult::ReturnChoice {
        choice,
        workspace_code,
    } = reviews.returning(config, location, NamedCheckTarget::EnterReturn { entry })
    else {
        panic!("deliberate entry must recover the original cue");
    };
    assert_ne!(entry, choice);
    (entry, choice, workspace_code)
}

// Exercise the worker boundaries in a fixed order without depending on the
// blocking pool scheduler. Admission uses the registered command's boundary.
fn queue_eligibility<'a>(
    reviews: &'a ApplicantSetupReviews,
    config: &'a Path,
    location: &'a Path,
) -> impl FnOnce() -> NamedEnrollmentResult + 'a {
    let token = reviews
        .admit_return(NamedCheckTarget::ReturnEligibility {})
        .unwrap();
    move || reviews.returning_admitted(config, location, token)
}

#[test]
#[ignore = "needs an isolated account"]
fn older_queued_eligibility_cannot_replace_the_new_pages_choice_in_either_worker_order() {
    let (location, config) = isolated_application_paths();
    interrupt("complete", 86);
    let reviews = ApplicantSetupReviews::default();
    let mut observed = Vec::new();
    for (old_runs_first, page_replaced) in
        [(true, true), (false, true), (true, false), (false, false)]
    {
        let (_, prior_choice, _) = fresh_choice(&reviews, &config, &location);
        let old_worker = queue_eligibility(&reviews, &config, &location);
        if page_replaced {
            reviews.page_replaced();
        } else {
            // A departure inside the same document can only retire the last
            // choice it received. The newer eligibility still wins on admit.
            reviews.returning(
                &config,
                &location,
                NamedCheckTarget::LeaveReturn {
                    reference: prior_choice,
                },
            );
        }
        let new_worker = queue_eligibility(&reviews, &config, &location);
        let (old, new, choice) = if old_runs_first {
            let old = old_worker();
            let new = new_worker();
            let choice = enter_queued_result(&reviews, &config, &location, &new);
            (old, new, choice)
        } else {
            let new = new_worker();
            let choice = enter_queued_result(&reviews, &config, &location, &new);
            (old_worker(), new, choice)
        };
        assert!(matches!(new, NamedEnrollmentResult::ReturnAvailable { .. }));
        reviews.returning(
            &config,
            &location,
            NamedCheckTarget::LeaveReturn {
                reference: prior_choice,
            },
        );
        let keeps_new = matches!(
            reviews.returning(&config, &location, NamedCheckTarget::CheckReturn { choice }),
            NamedEnrollmentResult::Returned { current: true, .. }
        );
        observed.push((matches!(old, NamedEnrollmentResult::Held), keeps_new));
        reviews.page_replaced();
    }
    assert_eq!(observed, [(true, true); 4]);
}

fn enter_queued_result(
    reviews: &ApplicantSetupReviews,
    config: &Path,
    location: &Path,
    result: &NamedEnrollmentResult,
) -> Uuid {
    let NamedEnrollmentResult::ReturnAvailable { entry } = result else {
        panic!("new entry must qualify");
    };
    let NamedEnrollmentResult::ReturnChoice { choice, .. } = reviews.returning(
        config,
        location,
        NamedCheckTarget::EnterReturn { entry: *entry },
    ) else {
        panic!("new choice must qualify");
    };
    choice
}

fn with_selection_fixture(
    config: &Path,
    registry: &Path,
    mutate: impl FnOnce(&rusqlite::Connection),
) {
    let account = File::open(config).unwrap();
    assert_eq!(
        unsafe {
            libc::flock(
                std::os::fd::AsRawFd::as_raw_fd(&account),
                libc::LOCK_EX | libc::LOCK_NB,
            )
        },
        0,
    );
    let journal = registry.join("applicant-registry.sqlite3-journal");
    let witness = ObjectWitness::original(&File::open(&journal).unwrap(), false).unwrap();
    let connection =
        rusqlite::Connection::open(registry.join("applicant-registry.sqlite3")).unwrap();
    connection
        .execute_batch("PRAGMA journal_mode=PERSIST; PRAGMA synchronous=FULL;")
        .unwrap();
    mutate(&connection);
    connection.close().unwrap();
    assert_eq!(
        ObjectWitness::original(&File::open(journal).unwrap(), false).unwrap(),
        witness
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn ordinary_return_rejects_each_contradictory_namespace_binding_under_b() {
    use rusqlite::params;
    let (location, config) = isolated_application_paths();
    interrupt("complete", 86);
    let a_page = ApplicantSetupReviews::default();
    let (_, current_a, _) = fresh_choice(&a_page, &config, &location);
    assert!(matches!(
        a_page.returning(
            &config,
            &location,
            NamedCheckTarget::CheckReturn { choice: current_a }
        ),
        NamedEnrollmentResult::Returned { current: true, .. }
    ));
    let registry = reserved_child(&config, &location);
    let body = completed_body(&config.join("applicant-enrollment").join(PUBLISHED)).unwrap();
    let original: crate::applicant_enrollment_commands::EnrollmentReceipt =
        serde_json::from_value(body["enrollment"]["receipt"].clone()).unwrap();
    let original_child =
        Uuid::parse_str(body["enrollment"]["writing_child"].as_str().unwrap()).unwrap();
    let a_witness = serde_json::to_vec(
        &ObjectWitness::original(
            &File::open(registry.join(format!("applicant-writing-{}", original_child.simple())))
                .unwrap(),
            true,
        )
        .unwrap(),
    )
    .unwrap();

    let [operation, applicant, enrollment, generation, owner, child] =
        [42, 43, 44, 45, 46, 47].map(|value| [value; 16]);
    let intent = [60; 32];
    let sibling_dir = registry.join(format!(
        "applicant-writing-{}",
        Uuid::from_bytes(child).simple()
    ));
    fs::create_dir(&sibling_dir).unwrap();
    fs::set_permissions(&sibling_dir, fs::Permissions::from_mode(0o700)).unwrap();
    let b_witness = serde_json::to_vec(
        &ObjectWitness::original(&File::open(sibling_dir).unwrap(), true).unwrap(),
    )
    .unwrap();
    with_selection_fixture(&config, &registry, |db| {
        db.execute_batch("PRAGMA foreign_keys=ON; BEGIN IMMEDIATE;")
            .unwrap();
        db.execute(
            "INSERT INTO applicant_namespace_intents VALUES (?1,?2,?3,?4,?5,?6,?7,NULL,?8,?9)",
            params![
                operation,
                applicant,
                owner,
                intent,
                original.applicant_id.as_bytes().as_slice(),
                original.enrollment_generation.as_bytes().as_slice(),
                original.selection_generation.as_bytes().as_slice(),
                child,
                &b_witness,
            ],
        )
        .unwrap();
        db.execute("INSERT INTO applicant_bindings VALUES (?1,?2,?3,?4,'Synthetic applicant','654321-abcdef')",
            params![applicant, enrollment, operation, &b_witness]).unwrap();
        db.execute(
            "INSERT INTO applicant_receipts VALUES (?1,1,'enrollment','selected',?2,?3,?4,?5,?6)",
            params![operation, owner, intent, applicant, enrollment, generation],
        )
        .unwrap();
        db.execute(
            "UPDATE applicant_selection SET applicant=?1,enrollment=?2,generation=?3 WHERE slot=1",
            params![applicant, enrollment, generation],
        )
        .unwrap();
        db.execute_batch("COMMIT;").unwrap();
    });

    use crate::{
        applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority,
        saved_goal_entries::ApplicantAuthority,
    };
    let public = FirstApplicantAuthority::new(config.clone());
    let proof_held = || {
        public
            .with_hold(&location, Uuid::new_v4(), &mut |_| {
                panic!("a later applicant reached first reader")
            })
            .is_err()
    };
    assert!(proof_held());
    let (_, historical_a, a_code) = fresh_choice(&a_page, &config, &location);
    let b_page = ApplicantSetupReviews::default();
    let (_, b_visit, _) = fresh_choice(&b_page, &config, &location);
    assert!(matches!(
        b_page.returning(
            &config,
            &location,
            NamedCheckTarget::CheckReturn {
                choice: historical_a
            }
        ),
        NamedEnrollmentResult::Held
    ));
    assert_history(&b_page, &config, &location, b_visit, &a_code);
    assert_history(&a_page, &config, &location, historical_a, &a_code);

    let fold =
        |query: &str, restore: &str, changed: &[u8], original_bytes: &[u8], target: &[u8]| {
            with_selection_fixture(&config, &registry, |db| {
                db.execute_batch("PRAGMA foreign_keys=OFF;").unwrap();
                assert_eq!(db.execute(query, params![changed, target]).unwrap(), 1);
            });
            let held = matches!(
                ApplicantSetupReviews::default().returning(
                    &config,
                    &location,
                    NamedCheckTarget::ReturnEligibility {}
                ),
                NamedEnrollmentResult::Held
            );
            with_selection_fixture(&config, &registry, |db| {
                db.execute_batch("PRAGMA foreign_keys=OFF;").unwrap();
                assert_eq!(
                    db.execute(restore, params![original_bytes, target])
                        .unwrap(),
                    1
                );
            });
            let (_, restored, _) = fresh_choice(&a_page, &config, &location);
            assert_history(&a_page, &config, &location, restored, &a_code);
            held
        };
    let namespace = "UPDATE applicant_namespace_intents SET child_identity=?1 WHERE operation=?2";
    let selected_owner = "UPDATE applicant_receipts SET owner=?1 WHERE operation=?2";
    let selected_intent = "UPDATE applicant_receipts SET intent=?1 WHERE operation=?2";
    let observation = [
        fold(
            namespace,
            namespace,
            b"contradictory namespace witness",
            &a_witness,
            original.operation_id.as_bytes(),
        ),
        fold(
            selected_owner,
            selected_owner,
            &[94; 16],
            &owner,
            &operation,
        ),
        fold(
            selected_intent,
            selected_intent,
            &[94; 32],
            &intent,
            &operation,
        ),
    ];
    assert_eq!(observation, [true; 3]);

    // The independently controlled later selection cannot enter through the
    // account lock while a real passive snapshot is being projected.
    let (_, before_transition, _) = fresh_choice(&a_page, &config, &location);
    let queued = a_page
        .admit_return(NamedCheckTarget::CheckReturn {
            choice: before_transition,
        })
        .unwrap();
    crate::applicant_enrollment_bootstrap::linux::anchor::read_returning(
        &config,
        &location,
        |snapshot| {
            assert_eq!(
                snapshot.active.selection_generation,
                Uuid::from_bytes(generation)
            );
            let account = File::open(&config).unwrap();
            let status = unsafe {
                libc::flock(
                    std::os::fd::AsRawFd::as_raw_fd(&account),
                    libc::LOCK_EX | libc::LOCK_NB,
                )
            };
            assert_eq!(status, -1);
            assert_eq!(
                std::io::Error::last_os_error().kind(),
                std::io::ErrorKind::WouldBlock
            );
        },
    )
    .unwrap();
    let later_generation = [70u8; 16];
    with_selection_fixture(&config, &registry, |db| {
        db.execute_batch("PRAGMA foreign_keys=ON; BEGIN IMMEDIATE;")
            .unwrap();
        for (request, outcome) in [([71u8; 16], "selected"), ([72u8; 16], "already_current")] {
            db.execute(
                "INSERT INTO applicant_receipts VALUES (?1,1,'selection',?2,?3,?4,?5,?6,?7)",
                params![
                    request,
                    outcome,
                    [73u8; 16],
                    [74u8; 32],
                    original.applicant_id.as_bytes().as_slice(),
                    original.enrollment_generation.as_bytes().as_slice(),
                    later_generation
                ],
            )
            .unwrap();
        }
        db.execute(
            "UPDATE applicant_selection SET applicant=?1,enrollment=?2,generation=?3 WHERE slot=1",
            params![
                original.applicant_id.as_bytes().as_slice(),
                original.enrollment_generation.as_bytes().as_slice(),
                later_generation
            ],
        )
        .unwrap();
        db.execute_batch("COMMIT;").unwrap();
    });
    assert!(matches!(
        a_page.returning_admitted(&config, &location, queued),
        NamedEnrollmentResult::Held
    ));
    let before = [
        fs::read(registry.join("applicant-registry.sqlite3")).unwrap(),
        fs::read(registry.join("applicant-registry.sqlite3-journal")).unwrap(),
    ];
    assert!(proof_held());
    let (_, newer_a, _) = fresh_choice(&a_page, &config, &location);
    assert_history(&a_page, &config, &location, newer_a, &a_code);
    let after = [
        fs::read(registry.join("applicant-registry.sqlite3")).unwrap(),
        fs::read(registry.join("applicant-registry.sqlite3-journal")).unwrap(),
    ];
    assert_eq!(before, after);
    assert_eq!(original_settlement_counts(&config, &location), [2, 1, 4, 2]);
}

fn assert_history(
    reviews: &ApplicantSetupReviews,
    config: &Path,
    location: &Path,
    choice: Uuid,
    code: &str,
) {
    assert!(matches!(
        reviews.returning(config, location, NamedCheckTarget::CheckReturn { choice }),
        NamedEnrollmentResult::Returned { current: false, display_name, workspace_code, .. }
            if display_name == "Synthetic applicant" && workspace_code == code
    ));
}

#[test]
#[ignore = "needs an isolated account"]
fn fresh_return_checks_only_the_deliberately_chosen_original() {
    let (location, config) = isolated_application_paths();
    interrupt("complete", 86);
    let registry = reserved_child(&config, &location);
    let settled = config.join("applicant-enrollment").join(PUBLISHED);
    let snapshot = || {
        (
            original_bytes(&config),
            fs::read(&settled).unwrap(),
            fs::read(registry.join("applicant-registry.sqlite3")).unwrap(),
            fs::read(registry.join("applicant-registry.sqlite3-journal")).unwrap(),
        )
    };
    let before = snapshot();
    let reviews = ApplicantSetupReviews::default();
    let (entry, choice, code) = fresh_choice(&reviews, &config, &location);
    let verified = reviews.returning(&config, &location, NamedCheckTarget::CheckReturn { choice });
    fs::write(
        location
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("verified-choice-bridge.json"),
        serde_json::to_vec(&serde_json::json!({ "entry": entry, "result": &verified })).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        verified,
        NamedEnrollmentResult::Returned { choice: same, current: true, display_name, workspace_code }
            if same == choice && display_name == "Synthetic applicant" && workspace_code == code
    ));
    reviews.page_replaced();
    assert!(matches!(
        reviews.returning(&config, &location, NamedCheckTarget::CheckReturn { choice }),
        NamedEnrollmentResult::Held
    ));
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
    assert_eq!(snapshot(), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_renumbered_disk_keeps_the_applicant_verified_after_a_restart() {
    let (location, config) = isolated_application_paths();
    interrupt("complete", 86);
    let registry = reserved_child(&config, &location);
    let control = config.join("applicant-enrollment");
    let snapshot = || {
        (
            original_bytes(&config),
            fs::read(control.join(PUBLISHED)).unwrap(),
            fs::read(registry.join("applicant-registry.sqlite3")).unwrap(),
            fs::read(registry.join("applicant-registry.sqlite3-journal")).unwrap(),
        )
    };
    let before = snapshot();
    let _restarted = crate::recorded_object::renumbered_disk::restart();
    let reviews = ApplicantSetupReviews::default();
    let (_, choice, _) = fresh_choice(&reviews, &config, &location);
    assert!(matches!(
        reviews.returning(&config, &location, NamedCheckTarget::CheckReturn { choice }),
        NamedEnrollmentResult::Returned { current: true, .. }
    ));
    assert_eq!(snapshot(), before);

    let available = |choice_of: &ApplicantSetupReviews| {
        matches!(
            choice_of.returning(&config, &location, NamedCheckTarget::ReturnEligibility {}),
            NamedEnrollmentResult::ReturnAvailable { .. }
        )
    };
    for leaf in [
        control.join(PUBLISHED),
        control.join("original.json"),
        registry.join("applicant-registry.sqlite3"),
    ] {
        let displaced = leaf.with_extension("held");
        fs::rename(&leaf, &displaced).unwrap();
        fs::copy(&displaced, &leaf).unwrap();
        assert!(!available(&ApplicantSetupReviews::default()));
        fs::rename(&displaced, &leaf).unwrap();
    }
    fresh_choice(&ApplicantSetupReviews::default(), &config, &location);

    // A restored or moved profile has new inodes and handles.
    let displaced = config.join("held-enrollment");
    fs::rename(&control, &displaced).unwrap();
    fs::create_dir(&control).unwrap();
    fs::set_permissions(
        &control,
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )
    .unwrap();
    for entry in fs::read_dir(&displaced).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), control.join(entry.file_name())).unwrap();
    }
    assert!(!available(&ApplicantSetupReviews::default()));
    println!(
        "KAREERO_ACCOUNT_CHECK a_renumbered_disk_keeps_the_applicant_verified_after_a_restart"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn visible_completion_can_attest_parent_sync_with_fresh_custody_after_interruption() {
    let (location, config) = isolated_application_paths();
    // Exit before the writer can flush its witness or report a positive result.
    interrupt("digest-visible", 87);
    assert!(completed_body(&config.join("applicant-enrollment").join(PUBLISHED)).is_some());
    let reviews = ApplicantSetupReviews::default();
    let (_, choice, _) = fresh_choice(&reviews, &config, &location);
    assert!(matches!(
        reviews.returning(&config, &location, NamedCheckTarget::CheckReturn { choice }),
        NamedEnrollmentResult::Returned { current: true, .. }
    ));
}

#[test]
#[ignore = "needs an isolated account"]
fn fresh_return_holds_a_committed_predecessor_without_independent_settlement() {
    let (location, config) = isolated_application_paths();
    interrupt("closed", 82);
    let reviews = ApplicantSetupReviews::default();
    assert!(matches!(
        reviews.returning(&config, &location, NamedCheckTarget::ReturnEligibility {}),
        NamedEnrollmentResult::Held
    ));
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

#[test]
#[ignore = "needs an isolated account"]
fn fresh_return_holds_a_visible_publication_without_completion() {
    let (location, config) = isolated_application_paths();
    interrupt("renamed", 84);
    let reviews = ApplicantSetupReviews::default();
    assert!(matches!(
        reviews.returning(&config, &location, NamedCheckTarget::ReturnEligibility {}),
        NamedEnrollmentResult::Held
    ));
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

#[test]
#[ignore = "needs an isolated account"]
fn lost_returning_writing_root_retires_the_choice_even_after_restoration() {
    let (location, config) = isolated_application_paths();
    interrupt("complete", 86);
    let reviews = ApplicantSetupReviews::default();
    let (_, choice, _) = fresh_choice(&reviews, &config, &location);
    let body = completed_body(&config.join("applicant-enrollment").join(PUBLISHED)).unwrap();
    let child = Uuid::parse_str(body["enrollment"]["writing_child"].as_str().unwrap()).unwrap();
    let registry = reserved_child(&config, &location);
    let root = registry.join(format!("applicant-writing-{}", child.simple()));
    let moved = registry.join("held-original-writing-root");
    fs::rename(&root, &moved).unwrap();
    assert!(matches!(
        reviews.returning(&config, &location, NamedCheckTarget::CheckReturn { choice }),
        NamedEnrollmentResult::Held
    ));
    fs::rename(&moved, &root).unwrap();
    assert!(matches!(
        reviews.returning(&config, &location, NamedCheckTarget::CheckReturn { choice }),
        NamedEnrollmentResult::Held
    ));
    let (entry, fresh, _) = fresh_choice(&reviews, &config, &location);
    assert!(matches!(
        reviews.returning(
            &config,
            &location,
            NamedCheckTarget::LeaveReturn { reference: entry }
        ),
        NamedEnrollmentResult::Held
    ));
    assert!(matches!(
        reviews.returning(
            &config,
            &location,
            NamedCheckTarget::CheckReturn { choice: fresh }
        ),
        NamedEnrollmentResult::Held
    ));
    assert_ne!(fresh, choice);
}

#[test]
#[ignore = "needs an isolated account"]
fn interruption_after_registry_close_preserves_one_commit_without_evidence() {
    compare_interruption("closed", 82, None, false);
}

#[test]
#[ignore = "needs an isolated account"]
fn interruption_during_staging_leaves_only_the_staged_body() {
    compare_interruption("staging", 83, Some(STAGED), false);
}

#[test]
#[ignore = "needs an isolated account"]
fn interruption_after_rename_before_parent_sync_leaves_no_completion() {
    compare_interruption("renamed", 84, Some(PUBLISHED), false);
}

#[test]
#[ignore = "needs an isolated account"]
fn interruption_during_completion_leaves_an_unproved_publication() {
    compare_interruption("completing", 85, Some(PUBLISHED), false);
}

#[test]
#[ignore = "needs an isolated account"]
fn interruption_after_verified_completion_preserves_the_exact_published_evidence() {
    compare_interruption("complete", 86, Some(PUBLISHED), true);
}

/// Confirm once through the real review owner. Neither warm nor newly created
/// public-reader issuers need a prior historical Check.
#[test]
#[ignore = "needs an isolated account"]
fn first_selected_public_reader_holds_originals_and_both_parent_routes() {
    use crate::{
        applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority,
        saved_goal_entries::{
            ApplicantAuthority, ApplicantPurpose, ApplicantSelection, SavedGoalFeature,
            assert_first_public_routes,
        },
    };
    let (location, config) = isolated_application_paths();
    let issuer = FirstApplicantAuthority::new(config.clone());
    assert!(issuer.permits(ApplicantPurpose::Capture));
    assert!(issuer.permits(ApplicantPurpose::Feature(
        SavedGoalFeature::VerifiedOpenings
    )));
    assert!(!issuer.permits(ApplicantPurpose::AssessmentHistory));
    assert!(issuer.permits(ApplicantPurpose::PriorApplicationHistory));
    assert!(issuer.permits(ApplicantPurpose::Feature(
        SavedGoalFeature::FollowedCompanies
    )));
    let personal_purposes = [
        ApplicantPurpose::OpeningFacts,
        ApplicantPurpose::OpeningReview,
        ApplicantPurpose::OpeningCommit,
        ApplicantPurpose::OpeningHistory,
        ApplicantPurpose::PriorApplicationHistory,
    ];
    let goal = Uuid::new_v4();
    for purpose in personal_purposes {
        assert!(issuer.permits(purpose));
        assert!(
            issuer
                .with_purpose_hold(purpose, &location, goal, &mut |_| {
                    panic!("unenrolled personal purpose reached callback")
                })
                .is_err()
        );
    }
    assert!(
        issuer
            .with_hold(&location, goal, &mut |_| panic!(
                "unenrolled reader reached callback"
            ))
            .is_err()
    );
    assert!(!config.exists());
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    for purpose in personal_purposes {
        assert!(
            issuer
                .with_purpose_hold(purpose, &location, goal, &mut |_| {
                    panic!("unconfirmed personal purpose reached callback")
                })
                .is_err()
        );
    }
    assert!(
        issuer
            .with_hold(&location, goal, &mut |_| panic!(
                "unconfirmed review reached callback"
            ))
            .is_err()
    );
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = reviews.confirm_named(&config, &location, original.review_id)
    else {
        panic!("expected independently settled enrollment");
    };
    let expected = ApplicantSelection {
        applicant_id: receipt.applicant_id,
        enrollment_generation: receipt.enrollment_generation,
        selection_generation: receipt.selection_generation,
    };
    let registry = reserved_child(&config, &location);
    let settlement_path = config.join("applicant-enrollment").join(PUBLISHED);
    let body = completed_body(&settlement_path).unwrap();
    let writing_child =
        Uuid::parse_str(body["enrollment"]["writing_child"].as_str().unwrap()).unwrap();
    let writing = registry.join(format!("applicant-writing-{}", writing_child.simple()));
    let snapshot = || {
        (
            original_bytes(&config),
            fs::read(&settlement_path).unwrap(),
            fs::read(registry.join("applicant-registry.sqlite3")).unwrap(),
            fs::read(registry.join("applicant-registry.sqlite3-journal")).unwrap(),
            fs::read_dir(&writing).unwrap().count(),
        )
    };
    let before = snapshot();
    for native in [&issuer, &FirstApplicantAuthority::new(config.clone())] {
        native
            .with_hold(&location, goal, &mut |held| {
                assert_eq!(held.selection()?, expected);
                assert!(held.assessment_writing_root().is_none());
                assert_eq!(
                    ObjectWitness::original(held.original_profile(), true).unwrap(),
                    ObjectWitness::original(&File::open(&location).unwrap(), true).unwrap()
                );
                for fenced in [
                    &config,
                    &config
                        .join("applicant-enrollment")
                        .join("applicant-preparation.log"),
                ] {
                    let other = File::open(fenced).unwrap();
                    assert_eq!(
                        unsafe { libc::flock(other.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
                        -1
                    );
                    assert_eq!(
                        std::io::Error::last_os_error().kind(),
                        std::io::ErrorKind::WouldBlock
                    );
                }
                held.selection().map(|_| ())
            })
            .unwrap();
    }
    let writing_identity = ObjectWitness::original(&File::open(&writing).unwrap(), true).unwrap();
    for (purpose, directory) in [
        (ApplicantPurpose::Capture, false),
        (
            ApplicantPurpose::Feature(SavedGoalFeature::VerifiedOpenings),
            false,
        ),
        (ApplicantPurpose::OpeningFacts, false),
        (ApplicantPurpose::OpeningReview, false),
        (ApplicantPurpose::OpeningCommit, true),
        (ApplicantPurpose::OpeningHistory, true),
        (ApplicantPurpose::PriorApplicationHistory, false),
    ] {
        issuer
            .with_purpose_hold(purpose, &location, goal, &mut |held| {
                assert_eq!(held.selection()?, expected);
                let loan = held.assessment_writing_root();
                assert_eq!(loan.is_some(), directory);
                if let Some(loan) = loan {
                    assert_eq!(
                        ObjectWitness::original(loan, true).unwrap(),
                        writing_identity
                    );
                }
                Ok(())
            })
            .unwrap();
    }
    assert!(
        issuer
            .with_purpose_hold(
                ApplicantPurpose::AssessmentHistory,
                &location,
                goal,
                &mut |_| { panic!("unrelated purpose reached the enrolled directory") }
            )
            .is_err()
    );
    issuer
        .with_purpose_hold(
            ApplicantPurpose::Feature(SavedGoalFeature::FollowedCompanies),
            &location,
            goal,
            &mut |held| {
                assert_eq!(held.selection()?, expected);
                assert!(held.company_writing_root().is_none());
                assert!(held.assessment_writing_root().is_none());
                Ok(())
            },
        )
        .unwrap();
    let account = File::open(&config).unwrap();
    assert_eq!(
        unsafe { libc::flock(account.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
        0
    );
    assert!(
        issuer
            .with_hold(&location, goal, &mut |_| panic!(
                "blocked selection reached callback"
            ))
            .is_err()
    );
    drop(account);
    for original in [
        writing.clone(),
        registry.join("applicant-registry.sqlite3"),
        registry.join("applicant-registry.sqlite3-journal"),
    ] {
        let moved = registry.join("temporarily-displaced");
        assert!(
            issuer
                .with_hold(&location, goal, &mut |held| {
                    assert_eq!(held.selection()?, expected);
                    fs::rename(&original, &moved).unwrap();
                    fs::rename(&moved, &original).unwrap();
                    assert!(held.selection().is_err());
                    Ok(())
                })
                .is_err()
        );
        issuer
            .with_hold(&location, goal, &mut |held| {
                assert_eq!(held.selection()?, expected);
                Ok(())
            })
            .unwrap();
    }
    assert_eq!(snapshot(), before);

    // Both directory-borrowing actions retain the original absence observers
    // after their synchronous selection fence has been dropped.
    let control = config.join("applicant-enrollment");
    for purpose in [
        ApplicantPurpose::OpeningCommit,
        ApplicantPurpose::OpeningHistory,
    ] {
        for (leaf, conflict) in [
            (control.join("original.pending"), true),
            (control.join(STAGED), true),
            (registry.join("applicant-registry.sqlite3-wal"), true),
            (registry.join("applicant-registry.sqlite3-shm"), true),
            (control.join("synthetic-unrelated-sibling"), false),
            (registry.join("synthetic-unrelated-sibling"), false),
        ] {
            let mut pending = None;
            issuer
                .with_purpose_hold(purpose, &location, goal, &mut |held| {
                    assert_eq!(held.selection()?, expected);
                    assert!(held.assessment_writing_root().is_some());
                    pending = held.pending_continuity();
                    Ok(())
                })
                .unwrap();
            let pending = pending.unwrap();
            assert!(pending.current());
            {
                let account = File::open(&config).unwrap();
                let preparation = File::open(control.join("applicant-preparation.log")).unwrap();
                for file in [&account, &preparation] {
                    assert_eq!(
                        unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
                        0
                    );
                }
                drop(
                    File::options()
                        .write(true)
                        .create_new(true)
                        .open(&leaf)
                        .unwrap(),
                );
                fs::remove_file(&leaf).unwrap();
            }
            assert_eq!(pending.current(), !conflict);
            issuer
                .with_purpose_hold(purpose, &location, goal, &mut |held| {
                    assert_eq!(held.selection()?, expected);
                    assert!(held.assessment_writing_root().is_some());
                    Ok(())
                })
                .unwrap();
            assert_eq!(snapshot(), before);
        }
    }
    assert_first_public_routes(
        &location,
        &issuer,
        expected,
        &registry.join("applicant-registry.sqlite3"),
        &config,
    );
    assert_eq!(snapshot(), before);
}

#[test]
#[ignore = "needs an isolated account"]
fn a_warm_only_enrollment_cannot_lend_first_selected_public_custody() {
    use crate::{
        applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority,
        saved_goal_entries::{ApplicantAuthority, ApplicantPurpose},
    };
    let (location, config) = isolated_application_paths();
    interrupt("closed", 82);
    let issuer = FirstApplicantAuthority::new(config);
    assert!(
        issuer
            .with_hold(&location, Uuid::new_v4(), &mut |_| panic!(
                "unsettled predecessor reached public reader"
            ))
            .is_err()
    );
    for purpose in [
        ApplicantPurpose::OpeningFacts,
        ApplicantPurpose::OpeningReview,
        ApplicantPurpose::OpeningCommit,
        ApplicantPurpose::OpeningHistory,
    ] {
        assert!(
            issuer
                .with_purpose_hold(purpose, &location, Uuid::new_v4(), &mut |_| {
                    panic!("unsettled predecessor reached a personal action")
                })
                .is_err()
        );
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn a_completed_predecessor_lends_the_first_selection_on_a_new_process_without_check() {
    use crate::{
        applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority,
        saved_goal_entries::{ApplicantAuthority, ApplicantSelection, assert_first_public_routes},
    };
    let (location, config) = isolated_application_paths();
    interrupt("complete", 86);
    let body = completed_body(&config.join("applicant-enrollment").join(PUBLISHED)).unwrap();
    let receipt: crate::applicant_enrollment_commands::EnrollmentReceipt =
        serde_json::from_value(body["enrollment"]["receipt"].clone()).unwrap();
    let expected = ApplicantSelection {
        applicant_id: receipt.applicant_id,
        enrollment_generation: receipt.enrollment_generation,
        selection_generation: receipt.selection_generation,
    };
    let registry = reserved_child(&config, &location);
    let issuer = FirstApplicantAuthority::new(config.clone());
    issuer
        .with_hold(&location, Uuid::new_v4(), &mut |held| {
            assert_eq!(held.selection()?, expected);
            Ok(())
        })
        .unwrap();
    assert_first_public_routes(
        &location,
        &issuer,
        expected,
        &registry.join("applicant-registry.sqlite3-journal"),
        &config,
    );
}

mod company_shelf;
mod original_preparation;
mod personal_opening;
mod personal_opening_restart;
mod personal_reports;
mod protected_exclusions;
mod writing_current_person;
pub(crate) use writing_current_person::local_letter_test_owner;
