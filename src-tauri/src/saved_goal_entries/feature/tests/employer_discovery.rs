use super::personal_opening::{
    assess_request, check_request, confirmed, fact_input, personal_request, plan, review_request,
    reviewed_original,
};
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
use crate::{
    campaign::Error as CampaignError, profile_fact_store::ProfileFactStore,
    profile_facts::ConfirmationInput,
};
use provider_connections::company_source::observed_opening;
use serde_json::Value;
use serde_json::json;
use time::OffsetDateTime;

mod cold_replay;
mod deferred_application;
mod queued_application;

const PAGE: &str = "https://rail.example/teams/rail/jobs/engineer";
const BOARD: &str = "https://boards.greenhouse.io/synthetic/jobs/42";
const OTHER_PAGE: &str = "https://rail.example/teams/signal/jobs/engineer";
const OTHER_BOARD: &str = "https://boards.greenhouse.io/synthetic/jobs/43";
const TITLE: &str = "Rail engineer";
const RAIL_REGISTER: &str = "Synthetic 47";
const SIGNAL_REGISTER: &str = "Synthetic 83";
const PUBLISHER: &str = "Synthetic Rail Cooperative";
fn observed() -> i64 {
    static TIME: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *TIME.get_or_init(|| crate::campaign::now() - 60)
}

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
    let (page, opening) = observed_opening(body.as_bytes(), page, observed()).unwrap();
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
    registration: &str,
    scope: DecisionScopeChoice,
    at: i64,
) {
    let resolve = |account: &_| {
        Some(VerifiedEmployerEvidence {
            account: *account,
            company: saved.company,
            association: saved.association,
            observation: saved.observation,
            observed_at: OffsetDateTime::from_unix_timestamp(observed()).unwrap(),
            cue: format!("rail.example · {registration}"),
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

fn require_personal_purposes(
    fixture: &local_letter_test_owner::Fixture,
    entries: &Entries,
    caller: &Caller,
    issuer: &FirstApplicantAuthority,
    goal: Uuid,
    child: Uuid,
) {
    use std::{io::Error, os::fd::AsRawFd};
    let feature = SavedGoalFeature::VerifiedOpenings;
    for (purpose, reads_decisions, has_receipt_root) in [
        (ApplicantPurpose::Feature(feature), false, false),
        (ApplicantPurpose::OpeningFacts, true, false),
        (ApplicantPurpose::OpeningReview, true, false),
        (ApplicantPurpose::OpeningRetire, false, false),
        (ApplicantPurpose::OpeningHistory, false, true),
    ] {
        entries
            .with_feature_purpose_for(caller, child, feature, purpose, issuer, |held| {
                assert_eq!(held.assessment_root().is_ok(), has_receipt_root);
                assert!(
                    held.with_campaign_employer(|_, _, _| -> Result<(), Unavailable> {
                        panic!("passive purpose entered application review")
                    })
                    .is_err()
                );
                assert_eq!(
                    held.with_current_employer_decisions(|_, current| current())
                        .is_ok(),
                    reads_decisions
                );
                assert!(
                    held.with_assessment_publication(|_| -> Result<(), Unavailable> {
                        panic!("a passive purpose entered publication")
                    })
                    .is_err()
                );
                Ok(())
            })
            .unwrap();
    }
    let decision_owner = fixture
        .config
        .join("applicant-enrollment/employer-exclusions.owner");
    let displaced = decision_owner.with_extension("displaced");
    for has_policy in [true, false] {
        if !has_policy {
            std::fs::rename(&decision_owner, &displaced).unwrap();
        }
        entries
            .with_feature_purpose_for(
                caller,
                child,
                feature,
                ApplicantPurpose::OpeningCommit,
                issuer,
                |held| {
                    assert!(held.assessment_root().is_ok());
                    assert!(
                        held.with_employer_decisions(|_| -> Result<(), Unavailable> {
                            panic!("commit entered the shared lender")
                        })
                        .is_err()
                    );
                    held.with_assessment_publication(|publication| {
                        assert!(publication.current());
                        let competing = File::open(format!(
                            "/proc/self/fd/{}",
                            publication.directory().as_raw_fd()
                        ))
                        .unwrap();
                        assert_ne!(
                            unsafe {
                                libc::flock(competing.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB)
                            },
                            0
                        );
                        assert_eq!(
                            Error::last_os_error().raw_os_error(),
                            Some(libc::EWOULDBLOCK)
                        );
                        assert!(publication.matches(
                            held.applicant.applicant_id,
                            held.applicant.enrollment_generation,
                            goal
                        ));
                        assert!(!publication.matches(
                            held.applicant.applicant_id,
                            held.applicant.enrollment_generation,
                            Uuid::new_v4()
                        ));
                        assert_eq!(
                            publication.directory().metadata().unwrap().ino(),
                            held.assessment_root()?.metadata().unwrap().ino()
                        );
                        assert_eq!(
                            publication.with_decisions(|_, current| current()).is_ok(),
                            has_policy
                        );
                        assert!(publication.current());
                        Ok(())
                    })
                },
            )
            .unwrap();
    }
    std::fs::rename(displaced, decision_owner).unwrap();
}

#[test]
#[ignore = "needs an isolated account"]
fn discovery_joins_the_real_enrolled_company_and_policy_owners() {
    let fixture = local_letter_test_owner::enrolled_for_employer_decisions();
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
    let original = |child| read(child, purpose, PAGE, BOARD, observed());
    let proposals = queued_application::Proposals {
        entries: &entries,
        caller: &caller,
        issuer: &issuer,
    };
    proposals.unavailable(parent);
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
            observed()
        )
        .is_err()
    );
    require_personal_purposes(&fixture, &entries, &caller, &issuer, goal, child);
    let prepare_read = |child, request| {
        entries.compute_with_purpose(caller.clone(), child, feature, purpose, &issuer, |held| {
            crate::campaign::ComputedPublicRead::compute_json(held, request)
        })
    };
    let release_read = |pending| -> Result<serde_json::Value, Unavailable> {
        let wire = entries.release_for(
            &caller,
            feature,
            pending,
            &issuer,
            |held, computed: crate::campaign::ComputedPublicRead| computed.release(held),
        )?;
        let answer = crate::campaign::complete_read(purpose, Ok(wire)).map_err(|_| Unavailable)?;
        serde_json::from_str(&answer).map_err(|_| Unavailable)
    };
    let search = || json!({"action":"search","terms":"rail engineer","continuation":null});
    let results = |child| release_read(prepare_read(child, search()).unwrap()).unwrap();
    let pages = |child| {
        results(child)["openings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|job| job["sourceUrl"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let control = fixture.config.join("applicant-enrollment");
    let owner = control.join("employer-exclusions.owner");
    let owner_before = std::fs::read(&owner).unwrap();
    let requests = control.join("employer-exclusions.requests");
    let unused = original(child).unwrap();
    assert_eq!(unused.1, DiscoveryMatch::Unresolved);
    assert_eq!(original(child).unwrap(), unused);
    assert_eq!(std::fs::read(&owner).unwrap(), owner_before);
    assert!(!requests.exists());

    let saved = follow_opening(&fixture, goal, "rail", RAIL_REGISTER, PAGE, BOARD);
    let namesake = follow_opening(
        &fixture,
        goal,
        "signal",
        SIGNAL_REGISTER,
        OTHER_PAGE,
        OTHER_BOARD,
    );
    assert_ne!(saved.company, namesake.company);
    let [approved, sibling] = proposals.before_first_decision(child, &saved, &namesake);
    assert!(!requests.exists());
    assert_eq!(std::fs::read(&owner).unwrap(), owner_before);
    let clear = original(child).unwrap();
    assert_eq!(clear.1, DiscoveryMatch::Clear(saved.company));
    assert_ne!(clear.0, unused.0);
    for (page, board, now, expected) in [
        (PAGE, BOARD, observed() - 1, DiscoveryMatch::Unresolved),
        (
            PAGE,
            BOARD,
            observed() + 86_399,
            DiscoveryMatch::Clear(saved.company),
        ),
        (PAGE, BOARD, observed() + 86_400, DiscoveryMatch::Unresolved),
        (PAGE, BOARD, i64::MIN, DiscoveryMatch::Unresolved),
        (PAGE, OTHER_BOARD, observed(), DiscoveryMatch::Unresolved),
        (
            OTHER_PAGE,
            OTHER_BOARD,
            observed(),
            DiscoveryMatch::Clear(namesake.company),
        ),
    ] {
        assert_eq!(read(child, purpose, page, board, now).unwrap().1, expected);
    }

    // Real connector reads in both directions. No UI or substitute decision
    // callback chooses which of the two same-name publishers is eligible.
    for (posting, page) in [(42, PAGE), (43, OTHER_PAGE)] {
        crate::campaign::settle_employer_job(
            &fixture.root,
            goal,
            posting,
            page,
            PUBLISHER,
            TITLE,
            observed(),
        );
    }
    let campaign_before = crate::campaign::public_read_fixture_bytes(&fixture.root).unwrap();
    assert_eq!(pages(child), [BOARD, OTHER_BOARD]);
    let first = results(child);
    assert_eq!(first["unavailableSources"], json!([]));
    let preview = || json!({"action":"preview","reference":first["openings"][0]["reference"]});
    assert_eq!(
        release_read(prepare_read(child, preview()).unwrap()).unwrap()["status"],
        "available"
    );
    let personal = |entry, request| personal_request(&entries, &caller, &issuer, entry, request);
    let history = |entry| {
        personal(entry, json!({"action":"history","continuation":null})).unwrap()["rows"]
            .as_array()
            .unwrap()
            .clone()
    };
    let facts = ProfileFactStore::new(&fixture.root);
    let chosen = confirmed(&facts, fact_input(4, "Synthetic rail project"));
    let decoy = confirmed(&facts, fact_input(1, "Synthetic alternate project"));
    let reference = first["openings"][0]["reference"].as_str().unwrap();
    let offer = |reference: &str| json!({"action":"facts","reference":reference});
    let review = |reference: &str| review_request(reference, &plan(Some(&chosen)), false);
    assert!(matches!(
        personal(child, review(reference)),
        Err(CampaignError::StaleEvidence)
    ));
    let offered = personal(child, offer(reference)).unwrap();
    assert_eq!(offered.as_array().unwrap().len(), 2);
    assert!(offered.to_string().contains(&decoy.id));
    let superseded = reviewed_original(&personal(child, review(reference)).unwrap());
    let retired = reviewed_original(&personal(child, review(reference)).unwrap());
    assert_eq!(
        personal(child, assess_request(&superseded)),
        Err(CampaignError::StaleRevision)
    );
    assert_eq!(
        personal(child, json!({"action":"retire","original":retired})).unwrap(),
        Value::Null
    );
    assert_eq!(
        personal(child, assess_request(&retired)),
        Err(CampaignError::StaleRevision)
    );
    assert!(history(child).is_empty());

    let selected = personal(child, review(reference)).unwrap();
    assert_eq!(selected["facts"], json!([chosen]));
    assert_eq!(selected["receipt"]["observation"]["sourceUrl"], BOARD);
    let assessed = reviewed_original(&selected);
    assert_eq!(
        personal(child, check_request(&assessed)).unwrap(),
        Value::Null
    );
    // A competing native writer cannot establish a miss or consume the review.
    with_protected_writing(&fixture.config, &fixture.root, WritingAccess::Write, |_| {
        assert!(personal(child, assess_request(&assessed)).is_err());
        Ok(())
    })
    .unwrap();
    assert_eq!(
        personal(child, check_request(&assessed)).unwrap(),
        Value::Null
    );
    let receipt = personal(child, assess_request(&assessed)).unwrap();
    assert_eq!(receipt["decision"]["request"], assessed);
    assert_eq!(receipt["decision"]["personal"]["facts"], json!([chosen]));
    assert_eq!(
        receipt["decision"]["observation"],
        selected["receipt"]["observation"]
    );
    assert_eq!(history(child).len(), 1);
    assert!(!requests.exists());
    assert_eq!(std::fs::read(&owner).unwrap(), owner_before);
    let before_change = reviewed_original(&personal(child, review(reference)).unwrap());
    // An exact replay does not consume a later, independent review.
    assert_eq!(personal(child, assess_request(&assessed)).unwrap(), receipt);
    let mut conflicting = assessed.clone();
    conflicting["reviewDigest"] = json!("ab".repeat(32));
    assert_eq!(
        personal(child, assess_request(&conflicting)),
        Err(CampaignError::RequestConflict)
    );
    let late_page = prepare_read(child, search()).unwrap();
    let late_preview = prepare_read(child, preview()).unwrap();
    let entry = store::Entry { goal, entry: child };
    exclude_company(
        &fixture,
        entry,
        saved,
        RAIL_REGISTER,
        DecisionScopeChoice::AllGoals,
        observed(),
    );
    let originals_before = std::fs::read(&requests).unwrap();
    proposals.excluded(child, &approved, Some(&sibling));
    let changed = original(child).unwrap();
    assert_eq!(changed.1, DiscoveryMatch::Excluded(saved.company));
    assert_ne!(changed.0, clear.0);
    assert!(release_read(late_page).is_err());
    assert!(release_read(late_preview).is_err());
    assert!(personal(child, assess_request(&before_change)).is_err());
    assert_eq!(
        personal(child, check_request(&before_change)).unwrap(),
        Value::Null
    );
    assert_eq!(history(child).len(), 1);
    assert_eq!(pages(child), [OTHER_BOARD]);
    assert!(personal(child, offer(reference)).is_err());
    assert!(personal(child, review(reference)).is_err());
    assert_eq!(personal(child, check_request(&assessed)).unwrap(), receipt);
    assert_eq!(
        release_read(prepare_read(child, preview()).unwrap()).unwrap()["status"],
        "held"
    );
    assert_eq!(original(child).unwrap(), changed);
    assert_eq!(
        read(child, purpose, OTHER_PAGE, OTHER_BOARD, observed())
            .unwrap()
            .1,
        DiscoveryMatch::Clear(namesake.company)
    );
    assert_eq!(std::fs::read(&requests).unwrap(), originals_before);

    let displaced = owner.with_extension("displaced");
    std::fs::rename(&owner, &displaced).unwrap();
    assert!(original(child).is_err());
    proposals.unavailable(child);
    assert!(prepare_read(child, search()).is_err());
    assert_eq!(personal(child, check_request(&assessed)).unwrap(), receipt);
    assert_eq!(personal(child, assess_request(&assessed)).unwrap(), receipt);
    assert_eq!(history(child).len(), 1);
    std::fs::rename(displaced, owner).unwrap();
    assert_eq!(original(child).unwrap(), changed);

    with_protected_writing(&fixture.config, &fixture.root, WritingAccess::Write, |_| {
        assert!(original(child).is_err());
        proposals.unavailable(child);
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
    proposals.unavailable(child);
    assert_eq!(
        personal(later_child, check_request(&assessed)).unwrap(),
        Value::Null
    );
    assert!(personal(later_child, offer(reference)).is_err());
    let later_entry = store::Entry {
        goal: later_goal,
        entry: later_child,
    };
    assert_eq!(original(later_child).unwrap().1, DiscoveryMatch::Unresolved);
    assert!(pages(later_child).is_empty());
    assert_eq!(
        results(later_child)["unavailableSources"],
        json!(["employer_unconfirmed"])
    );
    let at_destination = follow_opening(&fixture, later_goal, "rail", RAIL_REGISTER, PAGE, BOARD);
    assert_eq!(at_destination.company, saved.company);
    assert_ne!(at_destination.association, saved.association);
    let excluded_later = original(later_child).unwrap();
    assert_eq!(excluded_later.1, DiscoveryMatch::Excluded(saved.company));
    assert!(pages(later_child).is_empty());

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
            observed() + 1
        ),
        ReceiptOutcome::Reinstated
    );
    let clear_later = original(later_child).unwrap();
    assert_eq!(clear_later.1, DiscoveryMatch::Clear(saved.company));
    assert_ne!(clear_later.0, excluded_later.0);
    assert_eq!(pages(later_child), [BOARD]);
    let local = proposals.other_destination(later_child, &approved);
    exclude_company(
        &fixture,
        later_entry,
        at_destination,
        RAIL_REGISTER,
        DecisionScopeChoice::ThisGoal,
        observed() + 2,
    );
    assert_eq!(
        original(later_child).unwrap().1,
        DiscoveryMatch::Excluded(saved.company)
    );
    assert!(pages(later_child).is_empty());
    proposals.excluded(later_child, &local, None);
    let agent_parent = entries.begin_open().unwrap();
    entries
        .accept_goal_with_applicant(&caller, agent_parent, goal, Some(&issuer))
        .unwrap();
    let session = Uuid::parse_str(
        &entries
            .transition(&caller, agent_parent, Move::OpenAgent, |root, id| {
                crate::goal_agent::original_person_session(root, &id.to_string())
                    .map(|_| ())
                    .map_err(|_| Unavailable)
            })
            .unwrap(),
    )
    .unwrap();
    let agent = entries
        .change_feature(&caller, session, feature, false, &issuer)
        .unwrap();
    let fresh = proposals.after_reinstatement(agent, &approved, &sibling);
    let current = results(agent);
    let agent_reference = current["openings"][0]["reference"].as_str().unwrap();
    assert_ne!(agent_reference, reference);
    assert!(personal(agent, offer(reference)).is_err());
    assert_eq!(personal(agent, check_request(&assessed)).unwrap(), receipt);
    let policy_before = std::fs::read(&requests).unwrap();
    assert_eq!(personal(agent, offer(agent_reference)).unwrap(), offered);
    let stale_fact = reviewed_original(&personal(agent, review(agent_reference)).unwrap());
    let corrected = confirmed(
        &facts,
        ConfirmationInput {
            fact_id: Some(chosen.id.clone()),
            expected_revision: Some(chosen.revision.clone()),
            ..fact_input(5, "Synthetic corrected contribution")
        },
    );
    assert!(personal(agent, assess_request(&stale_fact)).is_err());
    assert_eq!(
        personal(agent, check_request(&stale_fact)).unwrap(),
        Value::Null
    );
    assert_eq!(history(agent).len(), 1);
    let updated = personal(agent, offer(agent_reference)).unwrap();
    assert!(updated.as_array().unwrap().contains(&json!(corrected)));
    let reviewed = personal(
        agent,
        review_request(agent_reference, &plan(Some(&corrected)), false),
    )
    .unwrap();
    let second = reviewed_original(&reviewed);
    let again = personal(agent, assess_request(&second)).unwrap();
    assert_eq!(again["decision"]["personal"]["facts"], json!([corrected]));
    assert_eq!(personal(agent, check_request(&second)).unwrap(), again);
    assert_eq!(std::fs::read(&requests).unwrap(), policy_before);

    let reopened_child = open(goal);
    proposals.still_clear(reopened_child, &fresh);
    assert_eq!(history(reopened_child).len(), 2);
    assert_eq!(
        personal(reopened_child, assess_request(&assessed)).unwrap(),
        receipt
    );
    assert_eq!(
        personal(reopened_child, check_request(&second)).unwrap(),
        again
    );
    assert_eq!(pages(reopened_child), [BOARD, OTHER_BOARD]);
    assert_eq!(
        crate::campaign::public_read_fixture_bytes(&fixture.root).unwrap(),
        campaign_before
    );
    assert_eq!(
        original(reopened_child).unwrap().1,
        DiscoveryMatch::Clear(saved.company)
    );

    let cold_history = personal(
        reopened_child,
        json!({"action":"history","continuation":null}),
    )
    .unwrap();
    assert!(
        cold_replay::prove(
            &fixture,
            [goal, later_goal],
            &assessed,
            &receipt,
            &cold_history
        ),
        "the isolated cold assessment replay did not preserve the original receipt and stores"
    );
    assert_eq!(pages(reopened_child), [BOARD, OTHER_BOARD]);
    local_letter_test_owner::retire(&fixture);
    assert!(original(reopened_child).is_err());
    proposals.unavailable(reopened_child);
    println!("PROTECTED_EMPLOYER_DISCOVERY_ENROLLED_OWNER_CONFIRMED");
}
