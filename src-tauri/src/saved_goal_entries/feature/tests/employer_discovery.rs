use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::{
        Unconfirmed,
        anchor::{
            FirstApplicantAuthority, WritingAccess, exclusion_store::transaction as store,
            with_protected_writing,
        },
    },
    applicant_enrollment_review::local_letter_test_owner,
    employer_exclusion::native_decisions::{
        DecisionScopeChoice, VerifiedEmployerEvidence, prepared,
    },
    saved_goal_entries::DiscoveryMatch,
};
use time::OffsetDateTime;

#[test]
fn discovery_requires_its_enrolled_child_and_original_policy_even_without_companies() {
    let Some(fixture) = local_letter_test_owner::initialized() else {
        return;
    };
    let issuer = FirstApplicantAuthority::new(fixture.config.clone());
    let caller = Caller {
        window: "main".into(),
        profile: fixture.root.clone(),
    };
    let goal = Uuid::new_v4();
    GoalStore::new(&caller.profile)
        .create_goal(CreateGoalInput {
            id: goal.to_string(),
            title: "Synthetic goal for protected discovery".into(),
            aim: None,
        })
        .unwrap();
    let entries = Entries::default();
    let parent = entries.begin_open().unwrap();
    entries
        .accept_goal_with_applicant(&caller, parent, goal, Some(&issuer))
        .unwrap();
    let feature = SavedGoalFeature::VerifiedOpenings;
    let purpose = ApplicantPurpose::EmployerDiscovery;
    let read = |child, purpose| {
        entries.with_feature_purpose_for(&caller, child, feature, purpose, &issuer, |held| {
            held.with_employer_decisions(|evidence| {
                assert_eq!(
                    evidence.resolve(
                        "https://rail.example/jobs/engineer",
                        "https://boards.greenhouse.io/rail/jobs/41",
                        "Rail engineer",
                        "Synthetic Rail Cooperative",
                        2000,
                    ),
                    DiscoveryMatch::Unresolved,
                );
                Ok(evidence.binding().to_owned())
            })
        })
    };
    assert!(read(parent, purpose).is_err());
    let child = entries
        .change_feature(&caller, parent, feature, false, &issuer)
        .unwrap();
    assert!(read(child, ApplicantPurpose::Feature(feature)).is_err());
    let control = fixture.config.join("applicant-enrollment");
    let owner = control.join("employer-exclusions.owner");
    let owner_before = std::fs::read(&owner).unwrap();
    let requests = control.join("employer-exclusions.requests");
    let unused = read(child, purpose).unwrap();
    assert_eq!(read(child, purpose).unwrap(), unused);
    assert_eq!(std::fs::read(&owner).unwrap(), owner_before);
    assert!(!requests.exists());

    // The existing deliberate writer advances the original policy without
    // changing the destination or supplying a qualifying company association.
    let at = OffsetDateTime::from_unix_timestamp(2000).unwrap();
    let entry = store::Entry { goal, entry: child };
    let company = Uuid::new_v4();
    let association = Uuid::new_v4();
    let observation = Uuid::new_v4();
    let resolve = |account: &_| {
        Some(VerifiedEmployerEvidence {
            account: *account,
            company,
            association,
            observation,
            observed_at: at,
            cue: "rail.example · Synthetic registration".into(),
        })
    };
    let (review, exclusion) = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            let review = store::opening_coverage(owner, entry, &|| true, resolve)?;
            let exclusion = store::with_account(owner, entry, &|| true, |held| {
                prepared::freeze_exclusion(held, resolve, DecisionScopeChoice::AllGoals)
                    .map_err(|_| Unconfirmed)
            })?;
            Ok((review, exclusion))
        },
    )
    .unwrap();
    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            assert!(matches!(
                store::submit(
                    owner,
                    entry,
                    &|| true,
                    store::DeliberateDecision {
                        policy: store::ReviewedAction::Exclusion(&review),
                        request: &exclusion,
                        employer: store::EmployerLabel {
                            company_name: "Synthetic Rail Cooperative".into(),
                            domain: "rail.example".into(),
                        },
                        review: &|bytes| bytes == exclusion.as_bytes(),
                        retain: &|_| true,
                    },
                    || at,
                )?,
                store::CheckOutcome::Recorded { .. }
            ));
            Ok(())
        },
    )
    .unwrap();
    let originals_before = std::fs::read(&requests).unwrap();
    let changed = read(child, purpose).unwrap();
    assert_ne!(changed, unused);
    assert_eq!(read(child, purpose).unwrap(), changed);
    assert_eq!(std::fs::read(&requests).unwrap(), originals_before);

    let displaced = owner.with_extension("displaced");
    std::fs::rename(&owner, &displaced).unwrap();
    assert!(read(child, purpose).is_err());
    std::fs::rename(displaced, owner).unwrap();
    assert_eq!(read(child, purpose).unwrap(), changed);
    local_letter_test_owner::retire(&fixture);
    assert!(read(child, purpose).is_err());
    println!("PROTECTED_EMPLOYER_DISCOVERY_ENROLLED_OWNER_CONFIRMED");
}
