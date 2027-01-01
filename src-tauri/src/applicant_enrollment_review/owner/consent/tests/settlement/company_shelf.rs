use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::{
        FirstApplicantAuthority, WritingAccess, read_returning, with_protected_writing,
        writing_store::{
            self, DirectionAction, DirectionContent, DirectionIntent, WritingStoreRequest,
            WritingStoreState,
        },
    },
    saved_goal_entries::{
        ApplicantAuthority, ApplicantPurpose, ApplicantSelection, SavedGoalFeature,
        accept_company_extension_in_report_fixture, change_ordinary_reports, read_ordinary_reports,
        verify_ordinary_report_changes, write_ordinary_reports,
    },
};
use serde::Serialize;
use std::io::Write;

mod projection;

// This independent, test-only producer constructs the documented exact format
// under the disposable ordinary enrollment. No production writer is added.
#[derive(Clone, Serialize)]
struct Frame {
    version: u8,
    seq: u8,
    previous: String,
    event: &'static str,
    applicant: String,
    enrollment: String,
    selection: String,
    enrollment_operation: String,
    original_control_digest: String,
    settlement_digest: String,
    registry_scope: String,
    writing_child: String,
    writing_root: ObjectWitness,
    namespace: String,
    migration_operation: String,
    migration_intent: String,
    provisioning_operation: Option<String>,
    provisioning_intent: Option<String>,
    directory: Option<ObjectWitness>,
    main: Option<ObjectWitness>,
    journal: Option<ObjectWitness>,
    store_schema: Option<u8>,
    store_scope: Option<String>,
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut value = String::new();
    for byte in bytes {
        write!(value, "{byte:02x}").unwrap();
    }
    value
}

fn start_frame(config: &Path, location: &Path) -> Frame {
    let (control, prefix) = original_bytes(config);
    let settlement = config.join("applicant-enrollment").join(PUBLISHED);
    let settlement_bytes = fs::read(&settlement).unwrap();
    let body = completed_body(&settlement).unwrap();
    let enrollment = &body["enrollment"];
    let receipt: crate::applicant_enrollment_commands::EnrollmentReceipt =
        serde_json::from_value(enrollment["receipt"].clone()).unwrap();
    let registry = reserved_child(config, location).join("applicant-registry.sqlite3");
    let connection =
        rusqlite::Connection::open_with_flags(registry, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let scope: Vec<u8> = connection
        .query_row(
            "SELECT original_scope FROM applicant_registry WHERE slot=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(scope.len(), 32);
    let prefix_digest = Sha256::digest(prefix);
    let settlement_digest = Sha256::digest(settlement_bytes);
    let mut seed = Sha256::new();
    seed.update(b"kareero-company-lifecycle-chain-v1\0");
    seed.update(prefix_digest);
    seed.update(settlement_digest);
    seed.update(&scope);
    Frame {
        version: 1,
        seq: 1,
        previous: hex(&seed.finalize()),
        event: "migration_started",
        applicant: receipt.applicant_id.simple().to_string(),
        enrollment: receipt.enrollment_generation.simple().to_string(),
        selection: receipt.selection_generation.simple().to_string(),
        enrollment_operation: receipt.operation_id.simple().to_string(),
        original_control_digest: hex(&Sha256::digest(control)),
        settlement_digest: hex(&settlement_digest),
        registry_scope: hex(&scope),
        writing_child: Uuid::parse_str(enrollment["writing_child"].as_str().unwrap())
            .unwrap()
            .simple()
            .to_string(),
        writing_root: serde_json::from_value(enrollment["writing_original"].clone()).unwrap(),
        namespace: Uuid::new_v4().simple().to_string(),
        migration_operation: Uuid::new_v4().simple().to_string(),
        migration_intent: hex(&[42; 32]),
        provisioning_operation: None,
        provisioning_intent: None,
        directory: None,
        main: None,
        journal: None,
        store_schema: None,
        store_scope: None,
    }
}

fn frame_bytes(frame: &Frame) -> Vec<u8> {
    let payload = serde_json::to_vec(frame).unwrap();
    let mut framed = (payload.len() as u32).to_le_bytes().to_vec();
    framed.extend(Sha256::digest(&payload));
    framed.extend(payload);
    framed
}

fn write_extension(control: &Path, original_prefix: &[u8], extension: &[u8]) {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(control)
        .unwrap();
    file.write_all(original_prefix).unwrap();
    file.write_all(b"kareero-company-lifecycle-v1\n").unwrap();
    file.write_all(extension).unwrap();
    file.sync_all().unwrap();
}

fn fixture_registry_edit(registry: &Path, statement: &str) {
    let main = registry.join("applicant-registry.sqlite3");
    let journal = registry.join("applicant-registry.sqlite3-journal");
    let witness = |path: &Path| ObjectWitness::original(&File::open(path).unwrap(), false).unwrap();
    let before = (witness(&main), witness(&journal));
    let connection =
        rusqlite::Connection::open_with_flags(&main, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .unwrap();
    let mode: String = connection
        .query_row("PRAGMA journal_mode = PERSIST", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "persist");
    connection.execute_batch(statement).unwrap();
    connection.close().unwrap();
    assert_eq!((witness(&main), witness(&journal)), before);
}

fn fixture_registry_definition() -> String {
    let format = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../specs/follow-companies/contracts/company-shelf-reader.md"
    ));
    let (_, tail) = format
        .split_once("CREATE TABLE applicant_followed_companies (")
        .unwrap();
    let (definition, _) = tail
        .split_once(
            "
```",
        )
        .unwrap();
    format!("CREATE TABLE applicant_followed_companies ({definition}")
}

fn confirm_with_original_writing(
    location: &Path,
    config: &Path,
) -> crate::applicant_enrollment_commands::EnrollmentReceipt {
    let owner = ApplicantSetupReviews::default();
    let ReviewStatus::Generation { generation } = owner.review(ReviewAction::ReadGeneration, None)
    else {
        panic!("expected current review generation");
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
        panic!("expected original applicant proposal");
    };
    let (result, prepared) =
        owner.confirm_named_with_writing(config, location, presentation.review_id);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = result
    else {
        panic!("expected original settled applicant");
    };
    assert_eq!(prepared, Some(true));
    receipt
}

#[test]
#[ignore = "needs an isolated account"]
fn existing_writing_and_report_effects_keep_their_original_owner_after_company_extension() {
    let (location, config) = isolated_application_paths();
    let receipt = confirm_with_original_writing(&location, &config);
    let writing = |access, request| {
        let pending = with_protected_writing(&config, &location, access, |owner| {
            writing_store::prepare(owner, request, |_| Ok(()))
        })
        .unwrap();
        with_protected_writing(&config, &location, WritingAccess::Read, |owner| {
            pending.release(owner)
        })
        .unwrap()
        .outcome()
        .unwrap()
    };
    let content = |wording: &str| DirectionContent {
        wording: wording.into(),
        languages: vec!["it".into()],
    };
    let intent = DirectionIntent {
        operation: Uuid::new_v4(),
        expected_base: 0,
        action: DirectionAction::Save(content("Use the original confirmed wording.")),
    };
    let WritingStoreState::Settled {
        receipt: written,
        current,
    } = writing(
        WritingAccess::Write,
        WritingStoreRequest::Commit(intent.clone()),
    )
    .outcome
    else {
        panic!("expected original writing receipt");
    };
    let mut reports = write_ordinary_reports(&location, &config);

    let (_, prefix) = original_bytes(&config);
    let control = config
        .join("applicant-enrollment")
        .join("applicant-preparation.log");
    let registry = reserved_child(&config, &location);
    let frame = start_frame(&config, &location);
    write_extension(&control, &prefix, &frame_bytes(&frame));
    fixture_registry_edit(&registry, &fixture_registry_definition());
    assert_eq!(
        read_returning(&config, &location, |snapshot| snapshot.original).unwrap(),
        receipt
    );
    let observed = writing(
        WritingAccess::Read,
        WritingStoreRequest::CheckIntent(intent),
    );
    assert!(
        matches!(observed.outcome, WritingStoreState::Settled { receipt, current: same }
        if receipt == written && same == current)
    );

    accept_company_extension_in_report_fixture(&location, &config, &mut reports);
    read_ordinary_reports(&location, &config, &reports);
    change_ordinary_reports(&location, &config, &reports);
    verify_ordinary_report_changes(&location, &config, &reports);

    let revision = DirectionIntent {
        operation: Uuid::new_v4(),
        expected_base: current.revision,
        action: DirectionAction::Revise {
            direction: current.direction,
            content: content("Use the newly confirmed wording."),
        },
    };
    let after = writing(
        WritingAccess::Write,
        WritingStoreRequest::Commit(revision.clone()),
    );
    assert!(
        matches!(after.outcome, WritingStoreState::Settled { receipt, current: updated }
        if receipt.intent == revision && updated.direction == current.direction && updated.revision == current.revision + 1)
    );
    assert!(matches!(
        writing(
            WritingAccess::Read,
            WritingStoreRequest::CheckIntent(revision)
        )
        .outcome,
        WritingStoreState::Settled { .. }
    ));
    assert!(fs::read(&control).unwrap().starts_with(&prefix));
    println!("\nKAREERO_COMPANY_SHELF_CHECK existing originals=2 revisions=3");
}

#[test]
#[ignore = "needs an isolated account"]
fn previously_settled_applicant_has_direct_company_navigation_without_a_company_write() {
    let (location, config) = isolated_application_paths();
    let reviews = ApplicantSetupReviews::default();
    let (_, original) = begin_named_window(&reviews, &location, &config);
    let NamedEnrollmentResult::Confirmed {
        receipt,
        restart_verified: true,
        ..
    } = reviews.confirm_named(&config, &location, original.review_id)
    else {
        panic!("expected previously settled original applicant");
    };
    let native = FirstApplicantAuthority::new(config.clone());
    let before = original_bytes(&config);
    let goal = Uuid::new_v4();
    crate::goal_store::GoalStore::new(&location)
        .create_goal(crate::goals::CreateGoalInput {
            id: goal.to_string(),
            title: "Synthetic existing goal".into(),
            aim: None,
        })
        .unwrap();
    native
        .with_purpose_hold(
            ApplicantPurpose::Feature(SavedGoalFeature::FollowedCompanies),
            &location,
            goal,
            &mut |held| {
                assert_eq!(
                    held.selection()?,
                    ApplicantSelection {
                        applicant_id: receipt.applicant_id,
                        enrollment_generation: receipt.enrollment_generation,
                        selection_generation: receipt.selection_generation
                    }
                );
                Ok(())
            },
        )
        .unwrap();
    crate::saved_goal_entries::assert_company_shelf_wire(
        &location,
        &native,
        goal,
        serde_json::json!({"status":"first_review"}),
        true,
    );
    assert_eq!(original_bytes(&config), before);
    println!("\nKAREERO_COMPANY_SHELF_CHECK settled passive=1");
}

mod writer;

#[test]
#[ignore = "needs an isolated account"]
fn review_an_official_source_and_recover_its_actual_follow_from_the_selected_goal() {
    let (location, config) = isolated_application_paths();
    confirm_with_original_writing(&location, &config);
    let native = FirstApplicantAuthority::new(config.clone());
    let saved_goal = || {
        let id = Uuid::new_v4();
        crate::goal_store::GoalStore::new(&location)
            .create_goal(crate::goals::CreateGoalInput {
                id: id.to_string(),
                title: "Look for engineering work in Torino".into(),
                aim: None,
            })
            .unwrap();
        id
    };
    let goal = saved_goal();
    let other = saved_goal();
    crate::saved_goal_entries::assert_direct_company_follow(
        &config, &location, &native, goal, other,
    );
    println!("\nKAREERO_COMPANY_SHELF_CHECK direct saved=1 returned=1");
}
