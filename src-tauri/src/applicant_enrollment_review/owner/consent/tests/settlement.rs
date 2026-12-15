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
fn closed_named_enrollment_publishes_exact_independent_settlement_once() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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
fn failed_settlement_publication_preserves_the_known_warm_result() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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
fn physical_settlement_copy_cannot_replace_the_original_evidence() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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
fn incomplete_or_extended_settlement_frames_do_not_verify() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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
fn withdrawal_before_staging_leaves_the_closed_original_without_evidence() {
    compare_withdrawal(Cut::BeforeSettlementStaging, None, false);
}

#[test]
fn admitted_staging_finishes_without_publishing_after_withdrawal() {
    compare_withdrawal(Cut::SettlementStagingAdmitted, Some(STAGED), false);
}

#[test]
fn withdrawal_before_publication_preserves_the_staged_body() {
    compare_withdrawal(Cut::SettlementStaged, Some(STAGED), false);
}

#[test]
fn admitted_publication_finishes_without_completion_after_withdrawal() {
    compare_withdrawal(Cut::SettlementPublicationAdmitted, Some(PUBLISHED), false);
}

#[test]
fn withdrawal_after_parent_sync_preserves_the_uncompleted_publication() {
    compare_withdrawal(Cut::SettlementParentSynced, Some(PUBLISHED), false);
}

#[test]
fn admitted_completion_finishes_without_releasing_the_retired_response() {
    compare_withdrawal(Cut::SettlementCompletionAdmitted, Some(PUBLISHED), true);
}

#[test]
#[ignore = "launched by the separate settlement interruption cases"]
fn stop_after_the_requested_settlement_effect() {
    let (location, config) = isolated_application_paths().unwrap();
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
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(code));
}

fn compare_interruption(checkpoint: &str, code: i32, expected_leaf: Option<&str>, completed: bool) {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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

#[test]
fn fresh_return_checks_only_the_deliberately_chosen_original() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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
    let (_, choice, code) = fresh_choice(&reviews, &config, &location);
    assert!(matches!(
        reviews.returning(&config, &location, NamedCheckTarget::CheckReturn { choice }),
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
fn visible_completion_can_attest_parent_sync_with_fresh_custody_after_interruption() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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
fn fresh_return_holds_a_committed_predecessor_without_independent_settlement() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    interrupt("closed", 82);
    let reviews = ApplicantSetupReviews::default();
    assert!(matches!(
        reviews.returning(&config, &location, NamedCheckTarget::ReturnEligibility {}),
        NamedEnrollmentResult::Held
    ));
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

#[test]
fn fresh_return_holds_a_visible_publication_without_completion() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
    interrupt("renamed", 84);
    let reviews = ApplicantSetupReviews::default();
    assert!(matches!(
        reviews.returning(&config, &location, NamedCheckTarget::ReturnEligibility {}),
        NamedEnrollmentResult::Held
    ));
    assert_eq!(original_settlement_counts(&config, &location), [1, 1, 1, 1]);
}

#[test]
fn lost_returning_writing_root_retires_the_choice_even_after_restoration() {
    let Some((location, config)) = isolated_application_paths() else {
        return;
    };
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
fn interruption_after_registry_close_preserves_one_commit_without_evidence() {
    compare_interruption("closed", 82, None, false);
}

#[test]
fn interruption_during_staging_leaves_only_the_staged_body() {
    compare_interruption("staging", 83, Some(STAGED), false);
}

#[test]
fn interruption_after_rename_before_parent_sync_leaves_no_completion() {
    compare_interruption("renamed", 84, Some(PUBLISHED), false);
}

#[test]
fn interruption_during_completion_leaves_an_unproved_publication() {
    compare_interruption("completing", 85, Some(PUBLISHED), false);
}

#[test]
fn interruption_after_verified_completion_preserves_the_exact_published_evidence() {
    compare_interruption("complete", 86, Some(PUBLISHED), true);
}
