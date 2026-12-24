use super::{transaction::*, *};
use crate::{
    applicant_enrollment_review::local_letter_test_owner,
    employer_exclusion::native_decisions::{
        DecisionScopeChoice, ReceiptOutcome, VerifiedEmployerEvidence, prepared,
    },
};
use std::cell::RefCell;
use time::OffsetDateTime;

fn entry(goal: Uuid) -> Entry {
    Entry {
        goal,
        entry: Uuid::new_v4(),
    }
}

fn employer() -> EmployerLabel {
    EmployerLabel {
        company_name: "Synthetic Rail Cooperative".into(),
        domain: "rail.example".into(),
    }
}

fn time() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(2_000).unwrap()
}

#[test]
fn deliberate_employer_transaction_reopens_the_original_and_closes_only_its_decision() {
    let Some(fixture) = local_letter_test_owner::initialized() else {
        return;
    };
    let goal = Uuid::new_v4();
    let first = entry(goal);
    let company = Uuid::new_v4();
    let association = Uuid::new_v4();
    let opening = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            assert!(
                read_page(owner, first, &|| true, ShelfPosition::first())?
                    .decisions
                    .ok_or(Unconfirmed)?
                    .rows
                    .is_empty()
            );
            with_account(owner, first, &|| true, |authority| {
                prepared::freeze_exclusion(
                    authority,
                    |account| {
                        Some(VerifiedEmployerEvidence {
                            account: *account,
                            company,
                            association,
                            observation: Uuid::new_v4(),
                            observed_at: OffsetDateTime::UNIX_EPOCH,
                            cue: "Synthetic Rail Cooperative, Utrecht".into(),
                        })
                    },
                    DecisionScopeChoice::ThisGoal,
                )
                .map_err(|_| Unconfirmed)
            })
        },
    )
    .unwrap();
    let requests = fixture
        .config
        .join("applicant-enrollment/employer-exclusions.requests");
    assert!(!requests.exists());
    let retained = RefCell::new(Vec::new());
    let original = opening.as_bytes();
    let review = |bytes: &[u8]| bytes == original;
    let retain = |bytes: &[u8]| {
        *retained.borrow_mut() = bytes.to_vec();
        true
    };
    let deliberate = || DeliberateDecision {
        request: &opening,
        employer: employer(),
        review: &review,
        retain: &retain,
    };
    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            assert!(
                submit(
                    owner,
                    first,
                    &|| true,
                    DeliberateDecision {
                        review: &|_| false,
                        ..deliberate()
                    },
                    || panic!("a withdrawn review entered the writer"),
                )
                .is_err()
            );
            assert!(!requests.exists());
            Ok(())
        },
    )
    .unwrap();

    let result = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| submit(owner, first, &|| true, deliberate(), time),
    )
    .unwrap();
    let CheckOutcome::Recorded {
        receipt,
        employer: recorded,
        ..
    } = result
    else {
        panic!("the deliberate original must be returned after passive recovery");
    };
    assert_eq!(receipt.outcome, ReceiptOutcome::Excluded);
    assert_eq!(recorded, employer());
    assert_eq!(retained.borrow().as_slice(), original);

    let later_entry = entry(goal);
    let later = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            with_account(owner, later_entry, &|| true, |authority| {
                prepared::freeze_exclusion(
                    authority,
                    |account| {
                        Some(VerifiedEmployerEvidence {
                            account: *account,
                            company,
                            association,
                            observation: Uuid::new_v4(),
                            observed_at: time(),
                            cue: "Synthetic Rail Network, Utrecht".into(),
                        })
                    },
                    DecisionScopeChoice::ThisGoal,
                )
                .map_err(|_| Unconfirmed)
            })
        },
    )
    .unwrap();
    let renamed = EmployerLabel {
        company_name: "Synthetic Rail Network".into(),
        ..employer()
    };
    let overlapping = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            submit(
                owner,
                later_entry,
                &|| true,
                DeliberateDecision {
                    request: &later,
                    employer: renamed.clone(),
                    review: &|bytes| bytes == later.as_bytes(),
                    retain: &|_| true,
                },
                || OffsetDateTime::from_unix_timestamp(2_001).unwrap(),
            )
        },
    )
    .unwrap();
    let CheckOutcome::Recorded {
        receipt,
        employer: winner,
        request_employer,
    } = overlapping
    else {
        panic!("the overlapping review must recover its own committed outcome");
    };
    assert_eq!(receipt.outcome, ReceiptOutcome::AlreadyExcluded);
    assert_eq!(receipt.decision.original_request(), original);
    assert_eq!(receipt.decision.cue, "Synthetic Rail Cooperative, Utrecht");
    assert_eq!(winner, employer());
    assert_eq!(request_employer, renamed);

    let returned = entry(goal);
    let after_commit = std::fs::read(&requests).unwrap();
    let closure = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            let other_goal = entry(Uuid::new_v4());
            assert!(
                read_page(owner, other_goal, &|| true, ShelfPosition::first())?
                    .decisions
                    .ok_or(Unconfirmed)?
                    .rows
                    .is_empty()
            );
            assert!(
                read_page(owner, other_goal, &|| true, ShelfPosition::first())?
                    .originals
                    .originals
                    .is_empty()
            );
            assert!(matches!(
                check(owner, other_goal, &|| true, original),
                Ok(CheckOutcome::Unconfirmed)
            ));
            let page = read_page(owner, returned, &|| true, ShelfPosition::first())?.originals;
            assert_eq!(page.originals.len(), 2);
            assert_eq!(page.originals[0].request, later.as_bytes());
            assert_eq!(page.originals[0].employer, renamed);
            assert_eq!(page.originals[1].request, original);
            let shelf = read_page(owner, returned, &|| true, ShelfPosition::first())?
                .decisions
                .ok_or(Unconfirmed)?;
            assert_eq!(shelf.rows.len(), 1);
            assert_eq!(shelf.rows[0].employer, employer());
            with_account(owner, returned, &|| true, |authority| {
                prepared::freeze_reinstatement(authority, &shelf.rows[0].decision)
                    .map_err(|_| Unconfirmed)
            })
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(&requests).unwrap(), after_commit);

    let close = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            submit(
                owner,
                returned,
                &|| true,
                DeliberateDecision {
                    request: &closure,
                    employer: employer(),
                    review: &|bytes| bytes == closure.as_bytes(),
                    retain: &|_| true,
                },
                || OffsetDateTime::from_unix_timestamp(2_002).unwrap(),
            )
        },
    )
    .unwrap();
    let CheckOutcome::Recorded { receipt, .. } = close else {
        panic!("the exact reinstatement must be returned after passive recovery");
    };
    assert_eq!(receipt.outcome, ReceiptOutcome::Reinstated);

    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            let latest = entry(goal);
            let CheckOutcome::Recorded { receipt, .. } = check(owner, latest, &|| true, original)?
            else {
                panic!("cold Check did not recover the original");
            };
            assert_eq!(receipt.outcome, ReceiptOutcome::Excluded);
            assert!(!receipt.decision.active);
            assert_eq!(receipt.decision.closure_request(), Some(closure.as_bytes()));
            let CheckOutcome::Recorded {
                receipt,
                employer: winner,
                request_employer,
            } = check(owner, latest, &|| true, later.as_bytes())?
            else {
                panic!("cold Check did not recover the overlapping review");
            };
            assert_eq!(receipt.outcome, ReceiptOutcome::AlreadyExcluded);
            assert!(!receipt.decision.active);
            assert_eq!(winner, employer());
            assert_eq!(request_employer, renamed);
            assert_eq!(
                read_page(owner, latest, &|| true, ShelfPosition::first())?
                    .originals
                    .originals
                    .len(),
                3
            );
            Ok(())
        },
    )
    .unwrap();
    // Simulate exit after retaining a later request, before changing the
    // established pair. Only a passive check of the prior results is safe.
    let interrupted = entry(goal);
    let staged = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            let frozen = with_account(owner, interrupted, &|| true, |authority| {
                prepared::freeze_exclusion(
                    authority,
                    |account| {
                        Some(VerifiedEmployerEvidence {
                            account: *account,
                            company,
                            association,
                            observation: Uuid::new_v4(),
                            observed_at: OffsetDateTime::UNIX_EPOCH,
                            cue: "Synthetic Rail Cooperative, Utrecht".into(),
                        })
                    },
                    DecisionScopeChoice::ThisGoal,
                )
                .map_err(|_| Unconfirmed)
            })?;
            let account = selected_account(owner, interrupted, &|| true)?;
            with_existing(owner, &|| true, |_, custody| {
                let mut retained = custody.open_requests()?;
                retained.stage(
                    account,
                    &frozen,
                    "Synthetic Rail Cooperative",
                    "rail.example",
                )?;
                Ok(frozen.as_bytes().to_vec())
            })
        },
    )
    .unwrap();
    let before_check = std::fs::read(&requests).unwrap();
    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            let latest = entry(goal);
            let page = read_page(owner, latest, &|| true, ShelfPosition::first())?;
            assert!(page.decisions.is_none());
            assert_eq!(page.originals.originals.len(), 4);
            let most_recent = &page.originals.originals[0];
            assert!(most_recent.pending);
            assert_eq!(most_recent.request, staged);
            assert!(page.originals.originals[1..].iter().all(|row| !row.pending));
            assert!(matches!(
                check(owner, latest, &|| true, &staged)?,
                CheckOutcome::Unconfirmed
            ));
            let CheckOutcome::Recorded { receipt, .. } = check(owner, latest, &|| true, original)?
            else {
                panic!("the pending request displaced a confirmed original")
            };
            assert_eq!(receipt.outcome, ReceiptOutcome::Excluded);
            assert_eq!(receipt.decision.closure_request(), Some(closure.as_bytes()));
            assert!(with_account(owner, latest, &|| true, |_| Ok(())).is_err());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(std::fs::read(&requests).unwrap(), before_check);

    println!(
        "KAREERO_EMPLOYER_STORE_CHECK deliberate_employer_transaction_reopens_the_original_and_closes_only_its_decision"
    );
}
