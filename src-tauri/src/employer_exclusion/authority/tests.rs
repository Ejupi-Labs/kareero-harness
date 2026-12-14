use std::cell::Cell;

use crate::employer_exclusion_fixture::{
    CARE_EMPLOYER, FixtureGoal, INSUFFICIENT_EMPLOYER_EVIDENCE, InsufficientEmployerEvidence,
    OPERATIONS_GOAL, OTHER_APPLICANT, OTHER_OPERATIONS_GOAL, PRIMARY_APPLICANT, RAIL_EMPLOYER,
};

use super::{ExclusionAccess, check_access};

#[test]
fn unavailable_current_applicant_or_goal_holds_before_any_supplier_read() {
    let unavailable = check_access(
        None::<&FixtureGoal>,
        |_| -> Result<Option<()>, ()> { panic!("no employer read without a held entry") },
        |_| panic!("no saved-goal check without a held entry"),
    );
    assert_eq!(unavailable, ExclusionAccess::Unavailable);
    assert_eq!(unavailable.code(), "unavailable");
}

#[test]
fn unavailable_employer_supplier_holds_without_a_later_goal_check() {
    let unavailable = check_access(
        Some(&OPERATIONS_GOAL),
        |entry| {
            assert_eq!(entry.applicant, PRIMARY_APPLICANT);
            Err::<Option<()>, _>(())
        },
        |_| panic!("an unavailable employer cannot produce a releasable result"),
    );
    assert_eq!(unavailable, ExclusionAccess::Unavailable);
}

#[test]
fn employer_owner_can_refuse_a_different_applicant_on_the_same_account_and_goal_id() {
    assert_eq!(PRIMARY_APPLICANT.account, OTHER_APPLICANT.account);
    assert_eq!(OPERATIONS_GOAL.id, OTHER_OPERATIONS_GOAL.id);
    let status = check_access(
        Some(&OTHER_OPERATIONS_GOAL),
        |held| {
            (held.applicant == PRIMARY_APPLICANT)
                .then_some(Some(&RAIL_EMPLOYER))
                .ok_or(())
        },
        |_| panic!("crossed applicant must be rejected before reply construction"),
    );
    assert_eq!(status, ExclusionAccess::Unavailable);
}

#[test]
fn availability_uses_the_same_held_entry_for_resolution_and_final_check() {
    let inspected = Cell::new(None);
    let status = check_access(
        Some(&OPERATIONS_GOAL),
        |held| {
            inspected.set(Some(held));
            Ok(Some(&RAIL_EMPLOYER))
        },
        |held| std::ptr::eq(inspected.get().unwrap(), held),
    );
    assert_eq!(status, ExclusionAccess::AuthorityConfirmed);
    assert_eq!(status.code(), "authority_confirmed");
}

#[test]
fn synthetic_namesakes_can_be_confirmed_with_separate_organization_records() {
    assert_eq!(RAIL_EMPLOYER.display_name, CARE_EMPLOYER.display_name);
    assert_eq!(RAIL_EMPLOYER.official_origin, CARE_EMPLOYER.official_origin);
    assert_ne!(
        RAIL_EMPLOYER.organization.record_id,
        CARE_EMPLOYER.organization.record_id
    );

    for employer in [&RAIL_EMPLOYER, &CARE_EMPLOYER] {
        assert_eq!(
            check_access(
                Some(&OPERATIONS_GOAL),
                |held| {
                    assert_eq!(held.applicant, PRIMARY_APPLICANT);
                    Ok(Some(employer))
                },
                |held| held == &OPERATIONS_GOAL,
            ),
            ExclusionAccess::AuthorityConfirmed
        );
    }
}

#[test]
fn inspected_shared_domain_or_posting_tenant_can_require_identity_confirmation() {
    for clue in INSUFFICIENT_EMPLOYER_EVIDENCE {
        let status = check_access(
            Some(&OPERATIONS_GOAL),
            |_| match clue {
                InsufficientEmployerEvidence::SharedDomain { .. }
                | InsufficientEmployerEvidence::PostingTenant { .. } => Ok(None::<()>),
            },
            |held| held == &OPERATIONS_GOAL,
        );
        assert_eq!(status, ExclusionAccess::EmployerIdentityUnconfirmed);
        assert_eq!(status.code(), "employer_identity_unconfirmed");
    }
}

#[test]
fn loss_of_current_entry_withholds_both_resolved_and_unresolved_replies() {
    for resolution in [Some(&RAIL_EMPLOYER), None] {
        let current = Cell::new(true);
        let status = check_access(
            Some(&OPERATIONS_GOAL),
            |_| {
                current.set(false);
                Ok(resolution)
            },
            |_| current.get(),
        );
        assert_eq!(status, ExclusionAccess::Unavailable);
    }
}
