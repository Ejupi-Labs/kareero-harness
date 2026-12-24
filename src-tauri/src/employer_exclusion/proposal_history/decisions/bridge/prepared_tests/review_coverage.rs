use super::*;

impl Fixture {
    fn selected_employer(&self) -> VerifiedEmployerEvidence {
        VerifiedEmployerEvidence {
            account: self.account.get(),
            company: id(11),
            association: id(12),
            observation: id(13),
            observed_at: at(1_000),
            cue: "Synthetic Rail Cooperative".to_owned(),
        }
    }

    fn review_coverage(&self) -> adapter::ReviewCoverage {
        let facts = self.selected_employer();
        self.read(|rows| adapter::review_coverage(Some(rows), self, &facts))
            .unwrap()
    }

    fn close_scope(
        &self,
        expected: LedgerHead,
        scope: DecisionScopeChoice,
        now: i64,
    ) -> SubmittedDecision {
        let shelf = self.read(|rows| adapter::shelf(rows, self, None)).unwrap();
        let decision = shelf
            .rows
            .iter()
            .find(|row| row.scope == scope && row.active)
            .unwrap();
        let request = adapter::freeze_reinstatement(self, decision).unwrap();
        self.submit(expected, &request, now)
    }

    fn recheck(
        &self,
        review: &adapter::ReviewCoverage,
        request: &FrozenRequest,
    ) -> NativeResult<()> {
        self.read(|rows| adapter::recheck_opening(Some(rows), self, review, request))
    }
}

#[test]
fn prepared_review_preserves_the_original_choice_when_only_an_exact_competing_opening_wins() {
    let owner = Fixture::new();
    let facts = owner.selected_employer();
    let before = owner.material();
    let review = adapter::review_coverage(None, &owner, &facts).unwrap();
    assert_eq!(
        review.active(),
        RemainingCoverage {
            all_goals: false,
            this_goal: false
        }
    );
    assert!(review.allows(DecisionScopeChoice::ThisGoal));
    assert!(review.allows(DecisionScopeChoice::AllGoals));
    assert_eq!(owner.material(), before);

    let held = owner.freeze(DecisionScopeChoice::ThisGoal);
    assert!(adapter::recheck_opening(None, &owner, &review, &held).is_ok());
    let winner = owner.freeze(DecisionScopeChoice::ThisGoal);
    let first = owner.submit(LedgerHead::empty(), &winner, 2_000);
    assert!(adapter::review_coverage(None, &owner, &owner.selected_employer()).is_err());
    let contents = owner.material();
    let overlap = owner.review_coverage();
    assert_eq!(
        overlap.active(),
        RemainingCoverage {
            all_goals: false,
            this_goal: true
        }
    );
    assert!(!overlap.allows(DecisionScopeChoice::ThisGoal));
    assert!(overlap.allows(DecisionScopeChoice::AllGoals));
    assert!(owner.recheck(&overlap, &held).is_err());
    assert_eq!(owner.material(), contents);

    owner.retain(&held);
    let PreparedPairResult::CommittedCandidate(outcome) = owner.write(|rows| {
        adapter::recheck_opening(Some(rows), &owner, &review, &held)?;
        adapter::submit(rows, &owner, first.head, &held, || at(2_001))
    }) else {
        panic!("one unchanged same-scope winner must be read back through the ordinary writer");
    };
    assert_eq!(outcome.receipt.outcome, ReceiptOutcome::AlreadyExcluded);
    assert_eq!(
        outcome.receipt.decision.original_request(),
        winner.as_bytes()
    );
    assert_eq!(
        owner
            .read(|rows| adapter::shelf(rows, &owner, None))
            .unwrap()
            .rows
            .len(),
        1
    );
    let broad = owner.freeze(DecisionScopeChoice::AllGoals);
    assert!(owner.recheck(&overlap, &broad).is_ok());
    owner.submit(outcome.head, &broad, 2_002);
    let both = owner.review_coverage();
    assert_eq!(
        both.active(),
        RemainingCoverage {
            all_goals: true,
            this_goal: true,
        }
    );
    assert!(!both.allows(DecisionScopeChoice::AllGoals));
    assert!(!both.allows(DecisionScopeChoice::ThisGoal));
}

#[test]
fn prepared_review_rejects_an_overlapping_change_and_an_entire_open_and_close_interval() {
    let owner = Fixture::new();
    let original = adapter::review_coverage(None, &owner, &owner.selected_employer()).unwrap();
    let local = owner.freeze(DecisionScopeChoice::ThisGoal);
    let broad = owner.freeze(DecisionScopeChoice::AllGoals);
    let opening = owner.submit(LedgerHead::empty(), &broad, 2_000);
    assert!(owner.recheck(&original, &local).is_err());

    let recorded = owner.review_coverage();
    assert_eq!(
        recorded.active(),
        RemainingCoverage {
            all_goals: true,
            this_goal: false
        }
    );
    assert!(!recorded.allows(DecisionScopeChoice::AllGoals));
    assert!(recorded.allows(DecisionScopeChoice::ThisGoal));
    assert!(owner.recheck(&recorded, &local).is_ok());
    owner.close_scope(opening.head, DecisionScopeChoice::AllGoals, 2_001);
    let contents = owner.material();
    assert_eq!(owner.review_coverage().active(), original.active());
    assert!(owner.recheck(&original, &broad).is_err());
    assert!(owner.recheck(&original, &local).is_err());
    assert!(owner.recheck(&recorded, &broad).is_err());
    assert!(owner.recheck(&recorded, &local).is_err());
    assert_eq!(owner.material(), contents);
}

#[test]
fn prepared_review_ignores_unrelated_history_and_holds_changed_identity_or_authority() {
    let owner = Fixture::new();
    let original = adapter::review_coverage(None, &owner, &owner.selected_employer()).unwrap();
    let local = owner.freeze(DecisionScopeChoice::ThisGoal);
    let unrelated = adapter::freeze_exclusion(
        &owner,
        |_| {
            Some(VerifiedEmployerEvidence {
                company: id(40),
                ..owner.selected_employer()
            })
        },
        DecisionScopeChoice::AllGoals,
    )
    .unwrap();
    let first = owner.submit(LedgerHead::empty(), &unrelated, 2_000);
    let live = owner.account.get();
    owner.account.set(Account {
        goal: id(41),
        entry: id(42),
        ..live
    });
    let other_goal = owner.freeze(DecisionScopeChoice::ThisGoal);
    let second = owner.submit(first.head, &other_goal, 2_001);
    assert!(owner.recheck(&original, &local).is_err());
    owner.account.set(live);

    let changed = adapter::freeze_exclusion(
        &owner,
        |_| {
            Some(VerifiedEmployerEvidence {
                observation: id(50),
                ..owner.selected_employer()
            })
        },
        DecisionScopeChoice::ThisGoal,
    )
    .unwrap();
    assert!(owner.recheck(&original, &changed).is_err());
    let wrong = VerifiedEmployerEvidence {
        account: Account {
            applicant: id(51),
            ..live
        },
        ..owner.selected_employer()
    };
    assert!(
        owner
            .read(|rows| adapter::review_coverage(Some(rows), &owner, &wrong))
            .is_err()
    );

    owner.retain(&local);
    let PreparedPairResult::CommittedCandidate(outcome) = owner.write(|rows| {
        adapter::recheck_opening(Some(rows), &owner, &original, &local)?;
        adapter::submit(rows, &owner, second.head, &local, || at(2_002))
    }) else {
        panic!("unrelated employer and goal histories must not invalidate the original choice");
    };
    assert_eq!(outcome.receipt.outcome, ReceiptOutcome::Excluded);
    assert_eq!(
        owner.review_coverage().active(),
        RemainingCoverage {
            all_goals: false,
            this_goal: true
        }
    );
}
