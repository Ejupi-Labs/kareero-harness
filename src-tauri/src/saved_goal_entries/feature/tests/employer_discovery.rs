use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::{
        Unconfirmed,
        anchor::{
            FirstApplicantAuthority, WritingAccess, exclusion_store::transaction as store,
            with_original_company_writer, with_protected_writing,
        },
        company_consent::{FollowInput, ReviewedObservation},
        company_shelf::follow::{self, FollowReceipt},
    },
    applicant_enrollment_review::local_letter_test_owner,
    employer_exclusion::native_decisions::{
        DecisionScopeChoice, FrozenRequest, ReceiptOutcome, VerifiedEmployerEvidence, prepared,
    },
    saved_goal_entries::DiscoveryMatch,
};
use provider_connections::company_source::observed_opening;
use serde_json::json;
use time::OffsetDateTime;

const PAGE: &str = "https://rail.example/teams/rail/jobs/engineer";
const BOARD: &str = "https://boards.greenhouse.io/rail/jobs/41";
const OTHER_PAGE: &str = "https://rail.example/teams/signal/jobs/engineer";
const OTHER_BOARD: &str = "https://boards.greenhouse.io/rail/jobs/42";
const TITLE: &str = "Rail engineer";
const PUBLISHER: &str = "Synthetic Rail Cooperative";
const OBSERVED: i64 = 2_000;

fn follow_opening(
    fixture: &local_letter_test_owner::Fixture,
    goal: Uuid,
    group: &str,
    registration: &str,
    page: &str,
    board: &str,
) -> FollowReceipt {
    let official = format!("https://rail.example/teams/{group}");
    let organization = format!("{official}#organization");
    let graph = json!({
        "@context": "https://schema.org",
        "@graph": [{
            "@type": "Organization", "@id": organization, "name": PUBLISHER, "url": official,
            "identifier": {"@type": "PropertyValue", "propertyID": "Trade register", "value": registration}
        }, {
            "@type": "WebPage", "url": page, "datePublished": "2026-03-01"
        }, {
            "@type": "JobPosting", "title": TITLE, "hiringOrganization": {"@id": organization},
            "mainEntityOfPage": page, "url": board
        }]
    });
    let body = format!(
        r#"<html><head><script type="application/ld+json">{graph}</script></head><body><main><h1>{PUBLISHER}</h1><p>Open position.</p></main></body></html>"#
    );
    let (page, opening) = observed_opening(body.as_bytes(), page, OBSERVED).unwrap();
    assert!(opening.is_some());
    let observation = ReviewedObservation::from_source_with_opening(page, opening).unwrap();
    with_original_company_writer(&fixture.config, &fixture.root, |writer| {
        let selection = writer.selection();
        let reviewed = FollowInput {
            owner: writer.owner().clone(),
            goal,
            request: Uuid::new_v4(),
            reason: "Synthetic private follow reason".into(),
            observation,
        }
        .freeze()?;
        writer.write_company_follow(
            &reviewed,
            &|actual, destination| *actual == selection && destination == goal,
            |rows, ready, first| follow::save(rows, ready, &reviewed, first),
            |rows, ready, first| {
                if first {
                    follow::confirm_first(rows, ready, &reviewed)
                } else {
                    follow::confirm(rows, ready, &reviewed)
                }
            },
        )
    })
    .unwrap()
}

fn submit_choice(
    fixture: &local_letter_test_owner::Fixture,
    entry: store::Entry,
    frozen: &FrozenRequest,
    policy: store::ReviewedAction<'_>,
    at: i64,
) -> ReceiptOutcome {
    with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Write,
        |owner| {
            let store::CheckOutcome::Recorded { receipt, .. } = store::submit(
                owner,
                entry,
                &|| true,
                store::DeliberateDecision {
                    policy,
                    request: frozen,
                    employer: store::EmployerLabel {
                        company_name: PUBLISHER.into(),
                        domain: "rail.example".into(),
                    },
                    review: &|bytes| bytes == frozen.as_bytes(),
                    retain: &|_| true,
                },
                || OffsetDateTime::from_unix_timestamp(at).unwrap(),
            )?
            else {
                return Err(Unconfirmed);
            };
            Ok(receipt.outcome)
        },
    )
    .unwrap()
}

fn exclude_company(
    fixture: &local_letter_test_owner::Fixture,
    entry: store::Entry,
    saved: FollowReceipt,
    scope: DecisionScopeChoice,
    at: i64,
) {
    let resolve = |account: &_| {
        Some(VerifiedEmployerEvidence {
            account: *account,
            company: saved.company,
            association: saved.association,
            observation: saved.observation,
            observed_at: OffsetDateTime::from_unix_timestamp(OBSERVED).unwrap(),
            cue: "rail.example · Synthetic 47".into(),
        })
    };
    let (review, exclusion) = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            let review = store::opening_coverage(owner, entry, &|| true, resolve)?;
            let exclusion = store::with_account(owner, entry, &|| true, |held| {
                prepared::freeze_exclusion(held, resolve, scope).map_err(|_| Unconfirmed)
            })?;
            Ok((review, exclusion))
        },
    )
    .unwrap();
    assert_eq!(
        submit_choice(
            fixture,
            entry,
            &exclusion,
            store::ReviewedAction::Exclusion(&review),
            at,
        ),
        ReceiptOutcome::Excluded,
    );
}

#[test]
fn discovery_joins_the_real_enrolled_company_and_policy_owners() {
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
    let read = |child, purpose, page, board, now| {
        entries.with_feature_purpose_for(&caller, child, feature, purpose, &issuer, |held| {
            held.with_employer_decisions(|evidence| {
                Ok((
                    evidence.binding().to_owned(),
                    evidence.resolve(page, board, TITLE, PUBLISHER, now),
                ))
            })
        })
    };
    let original = |child| read(child, purpose, PAGE, BOARD, OBSERVED);
    assert!(original(parent).is_err());
    let child = entries
        .change_feature(&caller, parent, feature, false, &issuer)
        .unwrap();
    assert!(
        read(
            child,
            ApplicantPurpose::Feature(feature),
            PAGE,
            BOARD,
            OBSERVED
        )
        .is_err()
    );
    let control = fixture.config.join("applicant-enrollment");
    let owner = control.join("employer-exclusions.owner");
    let owner_before = std::fs::read(&owner).unwrap();
    let requests = control.join("employer-exclusions.requests");
    let unused = original(child).unwrap();
    assert_eq!(unused.1, DiscoveryMatch::Unresolved);
    assert_eq!(original(child).unwrap(), unused);
    assert_eq!(std::fs::read(&owner).unwrap(), owner_before);
    assert!(!requests.exists());

    let saved = follow_opening(&fixture, goal, "rail", "Synthetic 47", PAGE, BOARD);
    let namesake = follow_opening(
        &fixture,
        goal,
        "signal",
        "Synthetic 83",
        OTHER_PAGE,
        OTHER_BOARD,
    );
    assert_ne!(saved.company, namesake.company);
    let clear = original(child).unwrap();
    assert_eq!(clear.1, DiscoveryMatch::Clear(saved.company));
    assert_ne!(clear.0, unused.0);
    for (page, board, now, expected) in [
        (PAGE, BOARD, OBSERVED - 1, DiscoveryMatch::Unresolved),
        (
            PAGE,
            BOARD,
            OBSERVED + 86_399,
            DiscoveryMatch::Clear(saved.company),
        ),
        (PAGE, BOARD, OBSERVED + 86_400, DiscoveryMatch::Unresolved),
        (PAGE, BOARD, i64::MIN, DiscoveryMatch::Unresolved),
        (PAGE, OTHER_BOARD, OBSERVED, DiscoveryMatch::Unresolved),
        (
            OTHER_PAGE,
            OTHER_BOARD,
            OBSERVED,
            DiscoveryMatch::Clear(namesake.company),
        ),
    ] {
        assert_eq!(read(child, purpose, page, board, now).unwrap().1, expected);
    }

    let entry = store::Entry { goal, entry: child };
    exclude_company(
        &fixture,
        entry,
        saved,
        DecisionScopeChoice::AllGoals,
        OBSERVED,
    );
    let originals_before = std::fs::read(&requests).unwrap();
    let changed = original(child).unwrap();
    assert_eq!(changed.1, DiscoveryMatch::Excluded(saved.company));
    assert_ne!(changed.0, clear.0);
    assert_eq!(original(child).unwrap(), changed);
    assert_eq!(
        read(child, purpose, OTHER_PAGE, OTHER_BOARD, OBSERVED)
            .unwrap()
            .1,
        DiscoveryMatch::Clear(namesake.company)
    );
    assert_eq!(std::fs::read(&requests).unwrap(), originals_before);

    let displaced = owner.with_extension("displaced");
    std::fs::rename(&owner, &displaced).unwrap();
    assert!(original(child).is_err());
    std::fs::rename(displaced, owner).unwrap();
    assert_eq!(original(child).unwrap(), changed);

    with_protected_writing(&fixture.config, &fixture.root, WritingAccess::Write, |_| {
        assert!(original(child).is_err());
        Ok(())
    })
    .unwrap();
    assert_eq!(original(child).unwrap(), changed);

    let later_goal = Uuid::new_v4();
    GoalStore::new(&caller.profile)
        .create_goal(CreateGoalInput {
            id: later_goal.to_string(),
            title: "Synthetic later destination".into(),
            aim: None,
        })
        .unwrap();
    let open = |goal| {
        let parent = entries.begin_open().unwrap();
        entries
            .accept_goal_with_applicant(&caller, parent, goal, Some(&issuer))
            .unwrap();
        entries
            .change_feature(&caller, parent, feature, false, &issuer)
            .unwrap()
    };
    let later_child = open(later_goal);
    let later_entry = store::Entry {
        goal: later_goal,
        entry: later_child,
    };
    assert_eq!(original(later_child).unwrap().1, DiscoveryMatch::Unresolved);
    let at_destination = follow_opening(&fixture, later_goal, "rail", "Synthetic 47", PAGE, BOARD);
    assert_eq!(at_destination.company, saved.company);
    assert_ne!(at_destination.association, saved.association);
    let excluded_later = original(later_child).unwrap();
    assert_eq!(excluded_later.1, DiscoveryMatch::Excluded(saved.company));

    let close = with_protected_writing(
        &fixture.config,
        &fixture.root,
        WritingAccess::Read,
        |owner| {
            let shelf =
                store::read_page(owner, later_entry, &|| true, store::ShelfPosition::first())?
                    .decisions
                    .ok_or(Unconfirmed)?;
            assert_eq!(shelf.rows.len(), 1);
            store::with_account(owner, later_entry, &|| true, |held| {
                prepared::freeze_reinstatement(held, &shelf.rows[0].decision)
                    .map_err(|_| Unconfirmed)
            })
        },
    )
    .unwrap();
    assert_eq!(
        submit_choice(
            &fixture,
            later_entry,
            &close,
            store::ReviewedAction::Reinstatement,
            OBSERVED + 1
        ),
        ReceiptOutcome::Reinstated
    );
    let clear_later = original(later_child).unwrap();
    assert_eq!(clear_later.1, DiscoveryMatch::Clear(saved.company));
    assert_ne!(clear_later.0, excluded_later.0);
    exclude_company(
        &fixture,
        later_entry,
        at_destination,
        DecisionScopeChoice::ThisGoal,
        OBSERVED + 2,
    );
    assert_eq!(
        original(later_child).unwrap().1,
        DiscoveryMatch::Excluded(saved.company)
    );
    let reopened_child = open(goal);
    assert_eq!(
        original(reopened_child).unwrap().1,
        DiscoveryMatch::Clear(saved.company)
    );

    local_letter_test_owner::retire(&fixture);
    assert!(original(reopened_child).is_err());
    println!("PROTECTED_EMPLOYER_DISCOVERY_ENROLLED_OWNER_CONFIRMED");
}
