use super::*;

fn id(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn account(availability: StoreAvailability) -> Account {
    Account {
        applicant: id(1),
        workspace: id(2),
        lineage: id(3),
        enrollment: id(4),
        selection: id(5),
        entry: id(6),
        goal: id(7),
        availability,
    }
}

fn employer() -> ProposalEmployer {
    ProposalEmployer {
        company: id(8),
        association: id(9),
        observation: id(10),
        observed_at: 1_000,
    }
}

fn history(ledger: Ledger) -> LedgerHistory {
    LedgerHistory {
        head: LedgerHead::of(Some(&ledger)),
        previous: None,
        latest_request: None,
        ledger: Some(ledger),
    }
}

fn opened(ledger: &mut Ledger, account: Account, company: Uuid, scope: Scope) -> DecisionId {
    let decision = DecisionId(id(50_000 + ledger.requests.len() as u128));
    operation(ledger, account, company, scope, Outcome::Opened(decision));
    decision
}

fn operation(ledger: &mut Ledger, account: Account, company: Uuid, scope: Scope, outcome: Outcome) {
    let custody = account.custody();
    let origin_goal = match scope {
        Scope::ApplicantWide => custody.entry.goal.goal,
        Scope::Goal(goal) => goal,
    };
    let action = match outcome {
        Outcome::Opened(_) => Action::Open,
        Outcome::Reinstated(decision) => Action::Close(decision),
        _ => unreachable!(),
    };
    ledger
        .apply(
            Fact {
                request: RequestId(id(20_000 + ledger.requests.len() as u128)),
                lineage: custody.lineage,
                scope: DecisionScope {
                    owner: custody.entry.goal.owner,
                    employer: EmployerId(company),
                    scope,
                },
                origin_goal,
                action,
                outcome,
                revision: Revision(ledger.revision + 1),
            },
            custody,
        )
        .unwrap();
}

fn issue(
    account: Account,
    history: Option<&LedgerHistory>,
    employer: ProposalEmployer,
) -> NativeResult<ApplicationStamp> {
    project_application(
        account,
        history,
        employer,
        id(11),
        id(12),
        |binding, evidence| binding.stamp(evidence),
    )?
}

fn check(
    account: Account,
    history: Option<&LedgerHistory>,
    employer: ProposalEmployer,
    stamp: Option<&ApplicationStamp>,
) -> ApplicationDecision {
    project_application(
        account,
        history,
        employer,
        id(11),
        id(12),
        |binding, evidence| binding.check(stamp, evidence),
    )
    .unwrap_or(ApplicationDecision::Held)
}

#[test]
fn exact_stamp_remains_readable_after_new_selection_and_rejects_substituted_evidence() {
    let fresh = account(StoreAvailability::Fresh);
    let employer = employer();
    let stamp = issue(fresh, None, employer).unwrap();
    let raw = serde_json::to_string(&stamp).unwrap();
    let restored = serde_json::from_str::<ApplicationStamp>(&raw).unwrap();
    let later = Account {
        selection: id(30),
        entry: id(31),
        ..fresh
    };
    assert_eq!(
        check(later, None, employer, Some(&restored)),
        ApplicationDecision::Clear
    );
    assert_eq!(
        check(later, None, employer, None),
        ApplicationDecision::Held
    );
    for different in [
        Account {
            applicant: id(32),
            ..later
        },
        Account {
            enrollment: id(33),
            ..later
        },
        Account {
            lineage: id(34),
            ..later
        },
        Account {
            workspace: id(35),
            ..later
        },
        Account {
            goal: id(36),
            ..later
        },
        Account {
            availability: StoreAvailability::Established,
            ..later
        },
    ] {
        assert_eq!(
            check(different, None, employer, Some(&restored)),
            ApplicationDecision::Held
        );
    }
    for different in [
        ProposalEmployer {
            company: id(37),
            ..employer
        },
        ProposalEmployer {
            association: id(38),
            ..employer
        },
        ProposalEmployer {
            observation: id(39),
            ..employer
        },
        ProposalEmployer {
            observed_at: 1_001,
            ..employer
        },
    ] {
        assert_eq!(
            check(later, None, different, Some(&restored)),
            ApplicationDecision::Held
        );
    }
    for (application, mandate) in [(id(39), id(12)), (id(11), id(39)), (Uuid::nil(), id(12))] {
        let result = project_application(
            later,
            None,
            employer,
            application,
            mandate,
            |binding, evidence| binding.check(Some(&restored), evidence),
        )
        .unwrap_or(ApplicationDecision::Held);
        assert_eq!(result, ApplicationDecision::Held);
    }
    assert!(issue(later, Some(&history(Ledger::default())), employer).is_err());
}

#[test]
fn complete_settled_intervals_distinguish_active_closed_and_unrelated_coverage() {
    let fresh = account(StoreAvailability::Fresh);
    let established = account(StoreAvailability::Established);
    let employer = employer();
    let older = issue(fresh, None, employer).unwrap();
    let mut ledger = Ledger::default();
    opened(&mut ledger, established, id(99), Scope::ApplicantWide);
    opened(
        &mut ledger,
        established,
        employer.company,
        Scope::Goal(GoalId(id(80))),
    );
    let mut observed = history(ledger);
    assert_eq!(
        check(established, Some(&observed), employer, Some(&older)),
        ApplicationDecision::Clear
    );
    let ledger = observed.ledger.as_mut().unwrap();
    let local = Scope::Goal(established.custody().entry.goal.goal);
    let goal_decision = opened(ledger, established, employer.company, local);
    let all_decision = opened(ledger, established, employer.company, Scope::ApplicantWide);
    assert_eq!(
        check(established, Some(&observed), employer, Some(&older)),
        ApplicationDecision::Excluded
    );
    assert_eq!(
        check(established, Some(&observed), employer, None),
        ApplicationDecision::Held
    );
    assert!(issue(established, Some(&observed), employer).is_err());
    operation(
        observed.ledger.as_mut().unwrap(),
        established,
        employer.company,
        Scope::ApplicantWide,
        Outcome::Reinstated(all_decision),
    );
    assert_eq!(
        check(established, Some(&observed), employer, Some(&older)),
        ApplicationDecision::Excluded
    );
    operation(
        observed.ledger.as_mut().unwrap(),
        established,
        employer.company,
        local,
        Outcome::Reinstated(goal_decision),
    );
    assert_eq!(
        check(established, Some(&observed), employer, Some(&older)),
        ApplicationDecision::FreshProposalRequired
    );
    let current = project_application(
        established,
        Some(&observed),
        employer,
        id(81),
        id(82),
        ApplicationBinding::stamp,
    )
    .unwrap()
    .unwrap();
    for (account, history, expected) in [
        (established, Some(&observed), ApplicationDecision::Clear),
        (fresh, None, ApplicationDecision::Held),
    ] {
        let actual = project_application(
            account,
            history,
            employer,
            id(81),
            id(82),
            |binding, evidence| binding.check(Some(&current), evidence),
        )
        .unwrap();
        assert_eq!(actual, expected);
    }
}

#[test]
fn revisions_before_the_complete_floor_hold_even_after_all_intervals_close() {
    let fresh = account(StoreAvailability::Fresh);
    let established = account(StoreAvailability::Established);
    let employer = employer();
    let too_old = issue(fresh, None, employer).unwrap();
    let mut ledger = Ledger::default();
    let local = Scope::Goal(established.custody().entry.goal.goal);
    let first = opened(&mut ledger, established, employer.company, local);
    operation(
        &mut ledger,
        established,
        employer.company,
        local,
        Outcome::Reinstated(first),
    );
    let mut observed = history(ledger);
    let at_floor = issue(established, Some(&observed), employer).unwrap();
    let ledger = observed.ledger.as_mut().unwrap();
    for _ in 0..MAX_INTERVALS {
        let next = opened(ledger, established, employer.company, local);
        operation(
            ledger,
            established,
            employer.company,
            local,
            Outcome::Reinstated(next),
        );
    }
    assert_eq!(
        check(established, Some(&observed), employer, Some(&too_old)),
        ApplicationDecision::Held
    );
    assert_eq!(
        check(established, Some(&observed), employer, Some(&at_floor)),
        ApplicationDecision::FreshProposalRequired
    );
}

#[test]
fn stamp_wire_refuses_noncanonical_unbounded_and_unknown_fields() {
    let fresh = account(StoreAvailability::Fresh);
    let stamp = issue(fresh, None, employer()).unwrap();
    let encoded = serde_json::to_value(stamp).unwrap();
    let original = encoded.as_str().unwrap();
    let unknown = format!("{{\"other\":1,{}}}", &original[1..original.len() - 1]);
    for raw in [format!(" {original}"), unknown, " ".repeat(4096)] {
        assert!(serde_json::from_value::<ApplicationStamp>(raw.into()).is_err());
    }
}
