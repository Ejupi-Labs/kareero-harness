use super::*;
use crate::employer_exclusion_fixture::{
    CARE_EMPLOYER, DESIGN_GOAL, FixtureGoal, INSUFFICIENT_EMPLOYER_EVIDENCE, OPERATIONS_GOAL,
    OTHER_APPLICANT, OTHER_OPERATIONS_GOAL, PRIMARY_APPLICANT, RAIL_EMPLOYER,
    SCOPED_EMPLOYER_INTERESTS, VerifiedFixtureEmployer,
};
use time::format_description::well_known::Rfc3339;

fn id(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn parse(value: &str) -> Uuid {
    Uuid::parse_str(value).unwrap()
}

struct Fixture {
    entry: LiveEntry,
    source: SourceId,
    employer: EmployerResolution,
    policy: PolicyRead,
}

impl Fixture {
    fn new(goal: FixtureGoal, employer: VerifiedFixtureEmployer, revision: u64) -> Self {
        let workspace = match goal.applicant.profile {
            "primary-applicant" => WorkspaceId(id(101)),
            "other-applicant" => WorkspaceId(id(102)),
            _ => panic!("unbound synthetic profile"),
        };
        let owner = Owner {
            applicant: ApplicantId(parse(goal.applicant.id)),
            workspace,
        };
        let entry = LiveEntry {
            goal: OwnedGoal {
                owner,
                goal: GoalId(parse(goal.id)),
            },
            enrollment: EnrollmentGeneration(parse(goal.applicant.enrollment_generation)),
            selection: SelectionGeneration(parse(goal.applicant.selection_generation)),
            entry: EntryGeneration(id(103)),
        };
        let source = SourceId(id(200));
        Self {
            entry,
            source,
            employer: EmployerResolution::Verified(VerifiedEmployer {
                employer: EmployerId(parse(employer.id)),
                source,
                verification: VerificationId(id(if employer == RAIL_EMPLOYER { 201 } else { 202 })),
                _observed_at: OffsetDateTime::parse(employer.organization.observed_at, &Rfc3339)
                    .unwrap(),
            }),
            policy: PolicyRead {
                entry,
                lineage: LineageId(id(300)),
                floor: Revision(0),
                current: Revision(revision),
            },
        }
    }

    fn employer_id(&self) -> EmployerId {
        let EmployerResolution::Verified(employer) = &self.employer else {
            panic!("expected verified fixture")
        };
        employer.employer
    }

    fn decision_scope(&self, scope: Scope) -> DecisionScope {
        DecisionScope {
            owner: self.entry.goal.owner,
            employer: self.employer_id(),
            scope,
        }
    }

    fn history<'a>(
        &'a self,
        applicant: &'a [Interval],
        goal: &'a [Interval],
    ) -> ApplicableHistory<'a> {
        ApplicableHistory {
            applicant: Coverage::Complete {
                read: &self.policy,
                scope: self.decision_scope(Scope::ApplicantWide),
                intervals: applicant,
            },
            goal: Coverage::Complete {
                read: &self.policy,
                scope: self.decision_scope(Scope::Goal(self.entry.goal.goal)),
                intervals: goal,
            },
        }
    }

    fn evidence<'a>(&'a self, history: Option<&'a ApplicableHistory<'a>>) -> CurrentEvidence<'a> {
        CurrentEvidence {
            requested: &self.entry,
            held: Some(&self.entry),
            source: self.source,
            employer: &self.employer,
            policy: Some(&self.policy),
            history,
        }
    }

    fn original(&self, number: u128) -> OriginalProposal {
        OriginalProposal {
            proposal: ProposalId(id(number)),
            authorization: AuthorizationId(id(number + 100)),
            target: Target {
                goal: self.entry.goal,
                employer: self.employer_id(),
                source: self.source,
            },
        }
    }

    fn new_stamp(
        &self,
        original: OriginalProposal,
        history: &ApplicableHistory<'_>,
    ) -> ProposalStamp {
        stamp(
            FreshAuthorization {
                original,
                entry: self.entry,
            },
            &self.evidence(Some(history)),
        )
        .unwrap()
    }
}

fn interval(scope: DecisionScope, number: u128, opened: u64, closed: Option<u64>) -> Interval {
    let decision = DecisionId(id(number));
    Interval {
        decision,
        scope,
        opened: Revision(opened),
        closure: closed.map(|revision| Closure {
            decision,
            scope,
            revision: Revision(revision),
        }),
    }
}

#[test]
fn shared_name_and_domain_do_not_merge_goals_or_applicants() {
    assert_eq!(RAIL_EMPLOYER.display_name, CARE_EMPLOYER.display_name);
    assert_eq!(RAIL_EMPLOYER.official_origin, CARE_EMPLOYER.official_origin);
    assert_ne!(
        RAIL_EMPLOYER.organization.record_id,
        CARE_EMPLOYER.organization.record_id
    );
    assert_eq!(PRIMARY_APPLICANT.account, OTHER_APPLICANT.account);
    assert_eq!(OPERATIONS_GOAL.id, OTHER_OPERATIONS_GOAL.id);
    let primary = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 5);
    let decision = interval(
        primary.decision_scope(Scope::Goal(primary.entry.goal.goal)),
        401,
        2,
        None,
    );
    let wide = interval(primary.decision_scope(Scope::ApplicantWide), 402, 3, None);
    // This test-only supplier presents complete exact scopes. Irrelevant
    // records are not allowed to masquerade as positive proof of absence.
    let future = FixtureGoal {
        id: "a7a74ac1-f042-4ddb-8872-dfdc2fe65a03",
        ..DESIGN_GOAL
    };
    for (goal, employer) in SCOPED_EMPLOYER_INTERESTS
        .iter()
        .map(|record| (record.goal, record.employer))
        .chain([(future, RAIL_EMPLOYER)])
    {
        let fixture = Fixture::new(goal, employer, 5);
        let exact_goal = fixture.decision_scope(Scope::Goal(fixture.entry.goal.goal));
        let exact_applicant = fixture.decision_scope(Scope::ApplicantWide);
        let individual = [decision]
            .into_iter()
            .filter(|item| item.scope == exact_goal)
            .collect::<Vec<_>>();
        let broad = [wide]
            .into_iter()
            .filter(|item| item.scope == exact_applicant)
            .collect::<Vec<_>>();
        assert_eq!(
            discovery(&fixture.evidence(Some(&fixture.history(&[], &individual)))),
            if goal == OPERATIONS_GOAL && employer == RAIL_EMPLOYER {
                DiscoveryPolicy::Excluded
            } else {
                DiscoveryPolicy::Clear
            }
        );
        assert_eq!(
            discovery(&fixture.evidence(Some(&fixture.history(&broad, &individual)))),
            if goal.applicant == PRIMARY_APPLICANT && employer == RAIL_EMPLOYER {
                DiscoveryPolicy::Excluded
            } else {
                DiscoveryPolicy::Clear
            }
        );
    }
}

#[test]
fn both_orders_of_reinstating_overlapping_scopes_keep_old_proposals_stale() {
    for close_goal_first in [true, false] {
        let mut fixture = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 1);
        let original = fixture.original(500);
        let old = fixture.new_stamp(original, &fixture.history(&[], &[]));
        let goal = fixture.decision_scope(Scope::Goal(fixture.entry.goal.goal));
        let applicant = fixture.decision_scope(Scope::ApplicantWide);
        let mut narrow = interval(goal, 401, 2, None);
        let mut broad = interval(applicant, 402, 3, None);
        fixture.policy.current = Revision(3);
        let active = fixture.history(std::slice::from_ref(&broad), std::slice::from_ref(&narrow));
        assert_eq!(
            discovery(&fixture.evidence(Some(&active))),
            DiscoveryPolicy::Excluded
        );
        assert_eq!(
            queued(&original, Some(&old), &fixture.evidence(Some(&active))),
            ProposalPolicy::Excluded
        );
        assert_eq!(
            stamp(
                FreshAuthorization {
                    original: fixture.original(501),
                    entry: fixture.entry
                },
                &fixture.evidence(Some(&active))
            ),
            Err(ProposalPolicy::Excluded)
        );

        fixture.policy.current = Revision(4);
        if close_goal_first {
            narrow = interval(goal, 401, 2, Some(4));
        } else {
            broad = interval(applicant, 402, 3, Some(4));
        }
        let remaining =
            fixture.history(std::slice::from_ref(&broad), std::slice::from_ref(&narrow));
        assert_eq!(
            discovery(&fixture.evidence(Some(&remaining))),
            DiscoveryPolicy::Excluded
        );
        fixture.policy.current = Revision(5);
        if close_goal_first {
            broad = interval(applicant, 402, 3, Some(5));
        } else {
            narrow = interval(goal, 401, 2, Some(5));
        }
        // Keep the arrays alive while the borrowed coverage is used below.
        let broad_items = [broad];
        let narrow_items = [narrow];
        let history = fixture.history(&broad_items, &narrow_items);
        let evidence = fixture.evidence(Some(&history));
        assert_eq!(discovery(&evidence), DiscoveryPolicy::Clear);
        for _ in 0..2 {
            assert_eq!(
                queued(&original, Some(&old), &evidence),
                ProposalPolicy::FreshProposalRequired
            );
        }
        let fresh = fixture.original(502);
        let new = fixture.new_stamp(fresh, &history);
        assert_eq!(new.revision, Revision(5));
        assert_eq!(queued(&fresh, Some(&new), &evidence), ProposalPolicy::Clear);
        assert_eq!(
            queued(&original, Some(&old), &evidence),
            ProposalPolicy::FreshProposalRequired
        );
    }
}

#[test]
fn worker_asleep_through_applicant_wide_exclusion_in_both_goals() {
    for goal in [OPERATIONS_GOAL, DESIGN_GOAL] {
        let mut fixture = Fixture::new(goal, RAIL_EMPLOYER, 1);
        let original = fixture.original(500);
        let old = fixture.new_stamp(original, &fixture.history(&[], &[]));
        fixture.policy.current = Revision(7);
        let applicable = [interval(
            fixture.decision_scope(Scope::ApplicantWide),
            401,
            2,
            Some(6),
        )];
        let history = fixture.history(&applicable, &[]);
        let evidence = fixture.evidence(Some(&history));
        assert_eq!(discovery(&evidence), DiscoveryPolicy::Clear);
        assert_eq!(
            queued(&original, Some(&old), &evidence),
            ProposalPolicy::FreshProposalRequired
        );
        let successor = fixture.original(501);
        let fresh = fixture.new_stamp(successor, &history);
        assert_eq!(
            queued(&successor, Some(&fresh), &evidence),
            ProposalPolicy::Clear
        );
        assert_eq!(
            queued(&successor, Some(&old), &evidence),
            ProposalPolicy::Held
        );
    }
}

#[test]
fn unrelated_changes_do_not_invalidate_original_proposal() {
    let mut fixture = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 1);
    let original = fixture.original(500);
    let old = fixture.new_stamp(original, &fixture.history(&[], &[]));
    let design = Fixture::new(DESIGN_GOAL, RAIL_EMPLOYER, 7);
    let care = Fixture::new(OPERATIONS_GOAL, CARE_EMPLOYER, 7);
    let other = Fixture::new(OTHER_OPERATIONS_GOAL, RAIL_EMPLOYER, 7);
    let unrelated = [
        interval(
            design.decision_scope(Scope::Goal(design.entry.goal.goal)),
            401,
            2,
            Some(3),
        ),
        interval(care.decision_scope(Scope::ApplicantWide), 402, 4, Some(5)),
        interval(other.decision_scope(Scope::ApplicantWide), 403, 2, Some(6)),
    ];
    fixture.policy.current = Revision(7);
    let wide = fixture.decision_scope(Scope::ApplicantWide);
    let narrow = fixture.decision_scope(Scope::Goal(fixture.entry.goal.goal));
    assert!(
        unrelated
            .iter()
            .all(|decision| decision.scope != wide && decision.scope != narrow)
    );
    // The global revision advanced, but these exact two positively covered
    // scopes still have no intervals.
    let history = fixture.history(&[], &[]);
    assert_eq!(
        queued(&original, Some(&old), &fixture.evidence(Some(&history))),
        ProposalPolicy::Clear
    );
    // Incorrectly attributed coverage is not silently discarded.
    let invalid = fixture.history(&unrelated, &[]);
    assert_eq!(
        queued(&original, Some(&old), &fixture.evidence(Some(&invalid))),
        ProposalPolicy::Held
    );
}

#[test]
fn history_floor_closed_boundary_and_inconsistent_clear_stamp() {
    let mut fixture = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 1);
    let original = fixture.original(500);
    let mut old = fixture.new_stamp(original, &fixture.history(&[], &[]));
    fixture.policy.current = Revision(9);
    fixture.policy.floor = Revision(4);
    let scope = fixture.decision_scope(Scope::ApplicantWide);
    let intervals = [interval(scope, 401, 2, Some(6))];
    let history = fixture.history(&intervals, &[]);
    let evidence = fixture.evidence(Some(&history));
    assert_eq!(
        queued(&original, Some(&old), &evidence),
        ProposalPolicy::Held
    );
    old.revision = Revision(5); // purported clear inside an interval crossing the floor
    assert_eq!(
        queued(&original, Some(&old), &evidence),
        ProposalPolicy::Held
    );
    old.revision = Revision(4);
    assert_eq!(
        queued(&original, Some(&old), &evidence),
        ProposalPolicy::Held
    );
    old.revision = Revision(6);
    assert_eq!(
        queued(&original, Some(&old), &evidence),
        ProposalPolicy::Clear
    );
    old.revision = Revision(10);
    assert_eq!(
        queued(&original, Some(&old), &evidence),
        ProposalPolicy::Held
    );

    let closed_at_floor = [interval(scope, 401, 2, Some(4))];
    let history = fixture.history(&closed_at_floor, &[]);
    old.revision = Revision(4);
    assert_eq!(
        queued(&original, Some(&old), &fixture.evidence(Some(&history))),
        ProposalPolicy::Clear
    );
    let later = [interval(scope, 402, 5, Some(7))];
    let history = fixture.history(&later, &[]);
    assert_eq!(
        queued(&original, Some(&old), &fixture.evidence(Some(&history))),
        ProposalPolicy::FreshProposalRequired
    );
}

#[test]
fn exact_original_authorization_owner_goal_employer_source_and_lineage_are_required() {
    let mut fixture = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 1);
    let original = fixture.original(500);
    let old = fixture.new_stamp(original, &fixture.history(&[], &[]));
    fixture.policy.current = Revision(5);
    let history = fixture.history(&[], &[]);
    let evidence = fixture.evidence(Some(&history));
    let mut wrong_proposal = original;
    wrong_proposal.proposal = ProposalId(id(99));
    let mut wrong_authorization = original;
    wrong_authorization.authorization = AuthorizationId(id(99));
    let mut wrong_goal = original;
    wrong_goal.target.goal.goal = GoalId(parse(DESIGN_GOAL.id));
    let mut wrong_applicant = original;
    wrong_applicant.target.goal.owner.applicant = ApplicantId(parse(OTHER_APPLICANT.id));
    let mut wrong_workspace = original;
    wrong_workspace.target.goal.owner.workspace = WorkspaceId(id(99));
    let mut wrong_employer = original;
    wrong_employer.target.employer = EmployerId(parse(CARE_EMPLOYER.id));
    let mut wrong_source = original;
    wrong_source.target.source = SourceId(id(99));
    for wrong in [
        wrong_proposal,
        wrong_authorization,
        wrong_goal,
        wrong_applicant,
        wrong_workspace,
        wrong_employer,
        wrong_source,
    ] {
        assert_eq!(queued(&wrong, Some(&old), &evidence), ProposalPolicy::Held);
    }
    assert_eq!(queued(&original, None, &evidence), ProposalPolicy::Held);
    let other_lineage = ProposalStamp {
        lineage: LineageId(id(99)),
        ..old
    };
    assert_eq!(
        queued(&original, Some(&other_lineage), &evidence),
        ProposalPolicy::Held
    );
    assert_eq!(
        queued(&original, Some(&old), &evidence),
        ProposalPolicy::Clear
    );
}

#[test]
fn live_entry_is_independent_of_stable_ownership_and_reentry_can_recheck_original() {
    let mut fixture = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 1);
    let original = fixture.original(500);
    let old = fixture.new_stamp(original, &fixture.history(&[], &[]));
    let retired = fixture.entry;
    fixture.entry.selection = SelectionGeneration(id(901));
    fixture.entry.entry = EntryGeneration(id(902));
    fixture.policy.entry = fixture.entry;
    fixture.policy.current = Revision(4);
    let history = fixture.history(&[], &[]);
    let mut evidence = fixture.evidence(Some(&history));
    evidence.held = Some(&retired);
    assert_eq!(discovery(&evidence), DiscoveryPolicy::Unavailable);
    assert_eq!(
        queued(&original, Some(&old), &evidence),
        ProposalPolicy::Held
    );
    evidence.held = None;
    assert_eq!(
        queued(&original, Some(&old), &evidence),
        ProposalPolicy::Held
    );
    evidence.held = Some(&fixture.entry);
    assert_eq!(
        queued(&original, Some(&old), &evidence),
        ProposalPolicy::Clear
    );
    assert_eq!(
        stamp(
            FreshAuthorization {
                original: fixture.original(501),
                entry: retired
            },
            &evidence
        ),
        Err(ProposalPolicy::Held)
    );
}

#[test]
fn aliases_require_dated_source_binding_and_unresolved_identity_requires_readable_policy() {
    let mut fixture = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 1);
    let original = fixture.original(500);
    let old = fixture.new_stamp(original, &fixture.history(&[], &[]));
    fixture.policy.current = Revision(4);
    fixture.employer = EmployerResolution::Verified(VerifiedEmployer {
        employer: EmployerId(parse(RAIL_EMPLOYER.id)),
        source: fixture.source,
        verification: VerificationId(id(777)),
        _observed_at: OffsetDateTime::parse("2026-10-06T09:00:00Z", &Rfc3339).unwrap(),
    });
    let matching = [interval(
        fixture.decision_scope(Scope::ApplicantWide),
        401,
        2,
        Some(3),
    )];
    let history = fixture.history(&matching, &[]);
    assert_eq!(
        queued(&original, Some(&old), &fixture.evidence(Some(&history))),
        ProposalPolicy::FreshProposalRequired
    );
    let EmployerResolution::Verified(alias) = &fixture.employer else {
        unreachable!()
    };
    let wrong_source = EmployerResolution::Verified(VerifiedEmployer {
        employer: alias.employer,
        source: SourceId(id(778)),
        verification: alias.verification,
        _observed_at: alias._observed_at,
    });
    let evidence = CurrentEvidence {
        employer: &wrong_source,
        ..fixture.evidence(Some(&history))
    };
    assert_eq!(discovery(&evidence), DiscoveryPolicy::Unavailable);

    for _clue in INSUFFICIENT_EMPLOYER_EVIDENCE {
        fixture.employer = EmployerResolution::Unconfirmed;
        let mut evidence = fixture.evidence(None);
        assert_eq!(discovery(&evidence), DiscoveryPolicy::IdentityConfirmation);
        assert_eq!(
            queued(&original, Some(&old), &evidence),
            ProposalPolicy::Held
        );
        evidence.policy = None;
        assert_eq!(discovery(&evidence), DiscoveryPolicy::Unavailable);
    }
    fixture.employer = EmployerResolution::Unavailable;
    assert_eq!(
        discovery(&fixture.evidence(None)),
        DiscoveryPolicy::Unavailable
    );
}

#[test]
fn a_clear_slice_alone_or_incomplete_or_contradictory_coverage_cannot_clear() {
    let mut fixture = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 8);
    let mut history = fixture.history(&[], &[]);
    history.goal = Coverage::Unavailable;
    assert_eq!(
        discovery(&fixture.evidence(Some(&history))),
        DiscoveryPolicy::Unavailable
    );
    let mut history = fixture.history(&[], &[]);
    history.applicant = Coverage::Unavailable;
    assert_eq!(
        discovery(&fixture.evidence(Some(&history))),
        DiscoveryPolicy::Unavailable
    );
    let mut stale_read = fixture.policy;
    stale_read.current = Revision(7);
    let mut history = fixture.history(&[], &[]);
    let Coverage::Complete { read, .. } = &mut history.goal else {
        unreachable!()
    };
    *read = &stale_read;
    assert_eq!(
        discovery(&fixture.evidence(Some(&history))),
        DiscoveryPolicy::Unavailable
    );
    let mut history = fixture.history(&[], &[]);
    let Coverage::Complete { scope, .. } = &mut history.goal else {
        unreachable!()
    };
    scope.scope = Scope::ApplicantWide;
    assert_eq!(
        discovery(&fixture.evidence(Some(&history))),
        DiscoveryPolicy::Unavailable
    );
    fixture.policy.floor = Revision(9);
    assert_eq!(
        discovery(&fixture.evidence(Some(&fixture.history(&[], &[])))),
        DiscoveryPolicy::Unavailable
    );
}

#[test]
fn conflicts_wrong_closures_and_over_limit_history_hold() {
    let fixture = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 9);
    let wide = fixture.decision_scope(Scope::ApplicantWide);
    let goal = fixture.decision_scope(Scope::Goal(fixture.entry.goal.goal));
    let valid = interval(wide, 401, 2, Some(4));
    let successor = interval(wide, 402, 5, None);
    let mut wrong_decision = successor;
    wrong_decision.closure = Some(Closure {
        decision: valid.decision,
        scope: wide,
        revision: Revision(6),
    });
    let mut wrong_scope = valid;
    wrong_scope.closure = Some(Closure {
        decision: valid.decision,
        scope: goal,
        revision: Revision(4),
    });
    for invalid in [
        vec![valid, valid],
        vec![valid, interval(wide, 402, 3, Some(5))],
        vec![interval(wide, 401, 2, None), successor],
        vec![valid, wrong_decision],
        vec![wrong_scope],
        vec![interval(wide, 401, 5, Some(4))],
        vec![interval(wide, 401, 5, Some(5))],
        vec![interval(wide, 401, 5, Some(10))],
        vec![interval(wide, 401, 10, None)],
        vec![interval(wide, 401, 0, None)],
    ] {
        assert_eq!(
            discovery(&fixture.evidence(Some(&fixture.history(&invalid, &[])))),
            DiscoveryPolicy::Unavailable
        );
    }
    let repeated_id = [interval(goal, 401, 6, None)];
    assert_eq!(
        discovery(&fixture.evidence(Some(&fixture.history(&[valid], &repeated_id)))),
        DiscoveryPolicy::Unavailable
    );
    let oversized = vec![valid; MAX_INTERVALS + 1];
    assert_eq!(
        discovery(&fixture.evidence(Some(&fixture.history(&oversized, &[])))),
        DiscoveryPolicy::Unavailable
    );
    let intervals = [valid, successor];
    let history = fixture.history(&intervals, &[]);
    assert_eq!(
        discovery(&fixture.evidence(Some(&history))),
        DiscoveryPolicy::Excluded
    );
}

#[test]
fn interval_work_limit_accepts_exact_bound_and_rejects_complete_larger_slice() {
    let fixture = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 1000);
    let scope = fixture.decision_scope(Scope::ApplicantWide);
    let intervals = (0..=MAX_INTERVALS)
        .map(|index| {
            let opened = index as u64 * 2 + 1;
            interval(scope, 1000 + index as u128, opened, Some(opened + 1))
        })
        .collect::<Vec<_>>();
    let within = fixture.history(&intervals[..MAX_INTERVALS], &[]);
    assert_eq!(
        discovery(&fixture.evidence(Some(&within))),
        DiscoveryPolicy::Clear
    );
    let over = fixture.history(&intervals, &[]);
    assert_eq!(
        discovery(&fixture.evidence(Some(&over))),
        DiscoveryPolicy::Unavailable
    );
}

#[test]
fn fresh_authorization_at_floor_and_closure_is_not_invalidated_by_earlier_interval() {
    let mut fixture = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 4);
    fixture.policy.floor = Revision(4);
    let scope = fixture.decision_scope(Scope::ApplicantWide);
    let closed = [interval(scope, 401, 2, Some(4))];
    let original = fixture.original(500);
    let original_history = fixture.history(&closed, &[]);
    let at_closure = fixture.new_stamp(original, &original_history);
    assert_eq!(at_closure.revision, Revision(4));
    fixture.policy.current = Revision(9);
    let later_history = fixture.history(&closed, &[]);
    assert_eq!(
        queued(
            &original,
            Some(&at_closure),
            &fixture.evidence(Some(&later_history)),
        ),
        ProposalPolicy::Clear
    );
}

#[test]
fn missing_owned_goal_or_stale_policy_read_cannot_supply_identity_confirmation() {
    let mut fixture = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 4);
    fixture.employer = EmployerResolution::Unconfirmed;
    let mut stale_read = fixture.policy;
    stale_read.entry.enrollment = EnrollmentGeneration(id(900));
    let mut evidence = fixture.evidence(None);
    evidence.policy = Some(&stale_read);
    assert_eq!(discovery(&evidence), DiscoveryPolicy::Unavailable);

    fixture.entry.goal.goal = GoalId(Uuid::nil());
    fixture.policy.entry = fixture.entry;
    assert_eq!(
        discovery(&fixture.evidence(None)),
        DiscoveryPolicy::Unavailable
    );
}

#[test]
fn another_verified_source_shares_the_exclusion_but_cannot_replace_the_proposal_target() {
    let first = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 1);
    let original = first.original(500);
    let stamp = first.new_stamp(original, &first.history(&[], &[]));
    let mut second = Fixture::new(OPERATIONS_GOAL, RAIL_EMPLOYER, 2);
    second.source = SourceId(id(778));
    second.employer = EmployerResolution::Verified(VerifiedEmployer {
        employer: first.employer_id(),
        source: second.source,
        verification: VerificationId(id(779)),
        _observed_at: OffsetDateTime::parse("2026-10-06T09:00:00Z", &Rfc3339).unwrap(),
    });

    let rule = [interval(
        first.decision_scope(Scope::ApplicantWide),
        401,
        2,
        None,
    )];
    let blocked = second.history(&rule, &[]);
    let active = second.evidence(Some(&blocked));
    assert_eq!(discovery(&active), DiscoveryPolicy::Excluded);
    let retargeted = second.original(500);
    assert_ne!(retargeted.target.source, original.target.source);
    assert_eq!(
        queued(&retargeted, Some(&stamp), &active),
        ProposalPolicy::Excluded
    );

    second.policy.current = Revision(3);
    let closed = [interval(
        first.decision_scope(Scope::ApplicantWide),
        401,
        2,
        Some(3),
    )];
    let reopened = second.history(&closed, &[]);
    let now = second.evidence(Some(&reopened));
    assert_eq!(discovery(&now), DiscoveryPolicy::Clear);
    assert_eq!(queued(&original, Some(&stamp), &now), ProposalPolicy::Held);
    assert_eq!(
        queued(&retargeted, Some(&stamp), &now),
        ProposalPolicy::Held
    );
    let fresh = second.original(501);
    let fresh_stamp = second.new_stamp(fresh, &reopened);
    assert_eq!(
        queued(&fresh, Some(&fresh_stamp), &now),
        ProposalPolicy::Clear
    );
}
