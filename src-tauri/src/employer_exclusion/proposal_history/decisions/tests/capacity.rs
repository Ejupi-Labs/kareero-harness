use super::*;

const ORDINARY_LIMIT: usize = 8_192;
const ABSOLUTE_LIMIT: usize = 16_384;

fn batch<T>(f: &Fixture, write: impl FnOnce(&Connection, &mut Ledger, Custody) -> T) -> T {
    let custody = f.custody.get();
    let mut writer = f.open();
    let transaction = writer
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let mut ledger = match load(&transaction, custody).unwrap() {
        Some(ledger) => ledger,
        None => {
            initialize(&transaction, custody).unwrap();
            Ledger::default()
        }
    };
    let result = write(&transaction, &mut ledger, custody);
    transaction.commit().unwrap();
    drop(writer);
    f.establish();
    result
}

fn counts(f: &Fixture) -> (usize, u64) {
    let db = f.read();
    let (operations, revision, rows, last): (i64, i64, i64, i64) = db
        .query_row(
            "SELECT operations,revision,
                    (SELECT count(*) FROM employer_exclusion_events),
                    (SELECT coalesce(max(sequence),0) FROM employer_exclusion_events)
             FROM employer_exclusion_meta WHERE singleton=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .unwrap();
    assert_eq!(operations, rows);
    assert_eq!(operations, last);
    (operations.try_into().unwrap(), revision.try_into().unwrap())
}

fn denied_new_request(f: &Fixture, request: &Request) {
    let before = material(f.root.path());
    let mut db = f.open();
    let guard = f.review_guard(&db, request);
    assert_eq!(
        submit(&mut db, &guard, request, || at(5_000)),
        Err(Unavailable)
    );
    drop(db);
    assert_eq!(f.check(request), Ok(Check::Unconfirmed));
    assert_eq!(material(f.root.path()), before);
}

fn replay(f: &Fixture, request: &Request, expected: &Recovery) {
    let before = material(f.root.path());
    let mut db = f.open();
    let guard = f.review_guard(&db, request);
    let result = recorded(
        submit(&mut db, &guard, request, || {
            panic!("an original replay must not get a new date")
        })
        .unwrap(),
    );
    drop(db);
    assert_eq!(&result, expected);
    assert_eq!(material(f.root.path()), before);
}

fn original_proposal(f: &Fixture, company: u128, source: u128) -> OriginalProposal {
    OriginalProposal {
        proposal: ProposalId(id(501)),
        authorization: AuthorizationId(id(502)),
        target: Target {
            goal: f.custody.get().entry.goal,
            employer: EmployerId(id(company)),
            source: SourceId(id(source)),
        },
    }
}

fn fresh_stamp(
    f: &Fixture,
    original: OriginalProposal,
    company: u128,
    source: u128,
) -> ProposalStamp {
    f.policy(source, company, |evidence| {
        stamp(
            FreshAuthorization {
                original,
                entry: f.custody.get().entry,
            },
            evidence,
        )
    })
    .unwrap()
    .unwrap()
}

fn queued_at(f: &Fixture, previous: ProposalStamp, company: u128, source: u128) -> ProposalPolicy {
    f.policy(source, company, |evidence| {
        queued(&previous.original, Some(&previous), evidence)
    })
    .unwrap()
}

#[test]
fn full_decision_store_reserves_reinstatement_without_reusing_original_requests() {
    let f = Fixture::new();
    let old_opening = f.request(1_000, f.goal(), Action::Open);
    let old_id = decision(&f.submit(&old_opening, 2_000));
    let old_closure = f.request(1_001, f.goal(), Action::Close(old_id));
    let old_result = f.submit(&old_closure, 2_001);
    let original = original_proposal(&f, 31, 41);
    let old_stamp = fresh_stamp(&f, original, 31, 41);
    assert_eq!(old_stamp.revision, Revision(2));

    let open_goal = f.request(2_000, f.goal(), Action::Open);
    let open_applicant = f.request(2_001, Scope::ApplicantWide, Action::Open);
    let open_other_goal = f.request_for(2_002, f.goal(), Action::Open, 32, 42);
    let open_other_applicant = f.request_for(2_003, Scope::ApplicantWide, Action::Open, 32, 42);
    let [goal_id, applicant_id, other_goal_id, other_applicant_id] =
        batch(&f, |db, ledger, custody| {
            let ids = [
                &open_goal,
                &open_applicant,
                &open_other_goal,
                &open_other_applicant,
            ]
            .map(|request| {
                append(db, ledger, custody, request, || at(2_100)).unwrap();
                ledger.active[&request.decision_scope()]
            });
            while ledger.requests.len() < ORDINARY_LIMIT - 1 {
                let number = ledger.requests.len();
                let (action, outcome) = if number % 2 == 0 {
                    (Action::Open, Outcome::AlreadyExcluded(ids[0]))
                } else {
                    (Action::Close(old_id), Outcome::Superseded(old_id))
                };
                let request = f.request(100_000 + number as u128, f.goal(), action);
                append(db, ledger, custody, &request, || at(2_200)).unwrap();
                assert_eq!(ledger.requests[&request.id].outcome, outcome);
            }
            assert_eq!(ledger.revision, 6);
            ids
        });
    assert_eq!(counts(&f), (8_191, 6));

    // The final ordinary slot can commit a no-effect outcome even though
    // policy ordering has stopped advancing.
    let last_ordinary = f.request(3_000, f.goal(), Action::Open);
    let last_result = f.submit(&last_ordinary, 3_000);
    assert_eq!(
        last_result.original.outcome,
        Outcome::AlreadyExcluded(goal_id)
    );
    assert_eq!(last_result.original.revision, Revision(6));
    assert_eq!(counts(&f), (8_192, 6));
    replay(&f, &last_ordinary, &last_result);
    assert_eq!(
        recorded(f.check(&old_closure).unwrap()).original,
        old_result.original
    );
    assert_eq!(queued_at(&f, old_stamp, 31, 41), ProposalPolicy::Excluded);

    let mut changed = last_ordinary.clone();
    changed.evidence.cue.push('!');
    let before = material(f.root.path());
    let mut writer = f.open();
    let guard = f.review_guard(&writer, &changed);
    assert_eq!(
        submit(&mut writer, &guard, &changed, || at(3_100)),
        Err(Unavailable)
    );
    drop(writer);
    assert_eq!(f.check(&changed), Err(Unavailable));
    assert_eq!(material(f.root.path()), before);

    for request in [
        f.request_for(3_001, f.goal(), Action::Open, 33, 43),
        f.request(3_002, f.goal(), Action::Open),
        f.request(3_003, f.goal(), Action::Close(old_id)),
        f.request(3_004, Scope::ApplicantWide, Action::Close(goal_id)),
    ] {
        denied_new_request(&f, &request);
    }

    // All of these guards refer to a real isolated store, but none grants the
    // authority required for this exact reinstatement.
    let stale = f.request(4_000, f.goal(), Action::Close(goal_id));
    let before = material(f.root.path());
    let original_custody = f.custody.get();
    let mut writer = f.open();
    let guard = f.review_guard(&writer, &stale);
    guard.valid.set(false);
    assert_eq!(
        submit(&mut writer, &guard, &stale, || at(3_200)),
        Err(Unavailable)
    );
    let other = f.open();
    let guard = f.review_guard(&other, &stale);
    assert_eq!(
        submit(&mut writer, &guard, &stale, || at(3_200)),
        Err(Unavailable)
    );
    drop(other);
    f.custody.set(Custody {
        entry: entry(2, 21, 100),
        ..original_custody
    });
    let guard = f.review_guard(&writer, &stale);
    assert_eq!(
        submit(&mut writer, &guard, &stale, || at(3_200)),
        Err(Unavailable)
    );
    f.custody.set(Custody {
        lineage: LineageId(id(51)),
        ..original_custody
    });
    let guard = f.review_guard(&writer, &stale);
    assert_eq!(
        submit(&mut writer, &guard, &stale, || at(3_200)),
        Err(Unavailable)
    );
    f.custody.set(original_custody);
    f.reenter(21, 101);
    let guard = f.review_guard(&writer, &stale);
    assert_eq!(
        submit(&mut writer, &guard, &stale, || at(3_200)),
        Err(Unavailable)
    );
    drop(writer);
    assert_eq!(f.check(&stale), Ok(Check::Unconfirmed));
    assert_eq!(material(f.root.path()), before);

    // A real transaction at capacity can record a reinstatement provisionally.
    // The second connection sees no outcome and rollback consumes no slot.
    let rolled_back = f.request(4_001, f.goal(), Action::Close(goal_id));
    let before = material(f.root.path());
    let mut writer = f.open();
    let transaction = writer
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let provisional =
        recorded(admit(&transaction, f.custody.get(), &rolled_back, || at(3_300)).unwrap());
    assert_eq!(provisional.original.outcome, Outcome::Reinstated(goal_id));
    assert_eq!(provisional.original.revision, Revision(7));
    assert_eq!(f.check(&rolled_back), Ok(Check::Unconfirmed));
    transaction.rollback().unwrap();
    drop(writer);
    assert_eq!(counts(&f), (8_192, 6));
    assert_eq!(f.check(&rolled_back), Ok(Check::Unconfirmed));
    assert_eq!(material(f.root.path()), before);

    // The guarded path also has to roll back an admitted closure if its live
    // ownership disappears before commit.
    let revoked = f.request(4_008, f.goal(), Action::Close(goal_id));
    let before = material(f.root.path());
    let mut writer = f.open();
    let mut guard = f.review_guard(&writer, &revoked);
    guard.revoke_at = Some(3);
    assert_eq!(
        submit(&mut writer, &guard, &revoked, || at(3_301)),
        Err(Unavailable)
    );
    assert_eq!(guard.calls.get(), 3);
    drop(writer);
    assert_eq!(f.check(&revoked), Ok(Check::Unconfirmed));
    assert_eq!(counts(&f), (8_192, 6));
    assert_eq!(material(f.root.path()), before);

    // Deliberately reviewed new closure, committed in a fresh process which
    // discards the reply. Its original receipt must survive both closures.
    let close_goal = f.request(4_002, f.goal(), Action::Close(goal_id));
    let output = child(&f, "committed", &close_goal, None);
    assert_eq!(output.status.code(), Some(85), "{output:?}");
    let recovered = recorded(f.check(&close_goal).unwrap());
    assert_eq!(recovered.original.outcome, Outcome::Reinstated(goal_id));
    assert_eq!(recovered.original.revision, Revision(7));
    assert_eq!(recovered.original.committed_at, date(at(4_000)).unwrap());
    assert!(recovered.currently_excluded);
    assert_eq!(counts(&f), (8_193, 7));
    replay(&f, &close_goal, &recovered);
    assert_eq!(
        f.policy(41, 31, discovery).unwrap(),
        DiscoveryPolicy::Excluded
    );
    denied_new_request(&f, &f.request(4_003, f.goal(), Action::Close(goal_id)));

    let close_applicant = f.request(4_004, Scope::ApplicantWide, Action::Close(applicant_id));
    let second = f.submit(&close_applicant, 4_001);
    assert_eq!(second.original.outcome, Outcome::Reinstated(applicant_id));
    assert_eq!(second.original.revision, Revision(8));
    assert_eq!(f.policy(41, 31, discovery).unwrap(), DiscoveryPolicy::Clear);
    assert_eq!(
        queued_at(&f, old_stamp, 31, 41),
        ProposalPolicy::FreshProposalRequired
    );
    let fresh_original = OriginalProposal {
        proposal: ProposalId(id(503)),
        authorization: AuthorizationId(id(504)),
        ..original
    };
    let fresh = fresh_stamp(&f, fresh_original, 31, 41);
    assert_eq!(fresh.revision, Revision(8));
    assert_eq!(queued_at(&f, fresh, 31, 41), ProposalPolicy::Clear);

    let settled = recorded(f.check(&close_goal).unwrap());
    assert_eq!(settled.original, recovered.original);
    assert_eq!(settled.decision, recovered.decision);
    assert!(!settled.currently_excluded);
    replay(&f, &close_goal, &settled);
    let mut changed_closure = close_goal.clone();
    changed_closure.action = Action::Close(applicant_id);
    let before = material(f.root.path());
    let mut writer = f.open();
    let guard = f.review_guard(&writer, &changed_closure);
    assert_eq!(
        submit(&mut writer, &guard, &changed_closure, || at(5_100)),
        Err(Unavailable)
    );
    drop(writer);
    assert_eq!(f.check(&changed_closure), Err(Unavailable));
    assert_eq!(material(f.root.path()), before);
    for request in [&open_goal, &close_goal, &open_applicant, &close_applicant] {
        let expected = recorded(f.check(request).unwrap());
        let before = material(f.root.path());
        let output = child(&f, "passive", request, Some(&expected));
        assert!(output.status.success(), "{output:?}");
        assert_eq!(material(f.root.path()), before);
    }

    // The opposite closure order in another verified employer is also
    // independent of the now-clear first employer.
    f.submit(
        &f.request_for(
            4_005,
            Scope::ApplicantWide,
            Action::Close(other_applicant_id),
            32,
            42,
        ),
        4_002,
    );
    assert_eq!(
        f.policy(42, 32, discovery).unwrap(),
        DiscoveryPolicy::Excluded
    );
    assert_eq!(f.policy(41, 31, discovery).unwrap(), DiscoveryPolicy::Clear);
    f.submit(
        &f.request_for(4_006, f.goal(), Action::Close(other_goal_id), 32, 42),
        4_003,
    );
    assert_eq!(counts(&f), (8_196, 10));
    assert_eq!(f.policy(42, 32, discovery).unwrap(), DiscoveryPolicy::Clear);
    assert_eq!(queued_at(&f, fresh, 31, 41), ProposalPolicy::Clear);
}

/// Construct a damaged fixture row with internally consistent compact and
/// receipt digests. This deliberately bypasses admission so reconstruction
/// itself must verify the sequence and the permitted policy transition.
fn insert_fixture_fact(db: &Connection, sequence: i64, record: &Recorded) {
    let encoded = encode(record).unwrap();
    let fact = Fact::from_record(record);
    let receipt_hash = receipt_digest(&encoded);
    let fact_hash = fact_digest(sequence, fact, &receipt_hash).unwrap();
    let scope_goal = match fact.scope.scope {
        Scope::ApplicantWide => None,
        Scope::Goal(goal) => Some(goal.0.to_string()),
    };
    let (action, target) = match fact.action {
        Action::Open => ("open", None),
        Action::Close(id) => ("close", Some(id.0.to_string())),
    };
    let outcome = match fact.outcome {
        Outcome::Opened(_) => "opened",
        Outcome::AlreadyExcluded(_) => "already",
        Outcome::Reinstated(_) => "reinstated",
        Outcome::Superseded(_) => "superseded",
    };
    db.execute(
        "INSERT INTO employer_exclusion_events VALUES
            (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
        params![
            sequence,
            fact.request.0.to_string(),
            fact.scope.owner.workspace.0.to_string(),
            fact.scope.owner.applicant.0.to_string(),
            fact.lineage.0.to_string(),
            fact.scope.employer.0.to_string(),
            fact.origin_goal.0.to_string(),
            scope_goal,
            action,
            target,
            outcome,
            fact.outcome.decision().0.to_string(),
            i64::try_from(fact.revision.0).unwrap(),
            &fact_hash[..],
            &receipt_hash[..],
            encoded,
        ],
    )
    .unwrap();
}

fn fixture_record(request: Request, outcome: Outcome, revision: u64) -> Recorded {
    Recorded {
        request,
        outcome,
        revision: Revision(revision),
        committed_at: date(at(5_000)).unwrap(),
    }
}

/// Each corruption is a separate committed fixture mutation. Restore the
/// previously valid fixture only after checking all real read/write entry
/// points hold and leave that corrupted original and its sidecars unchanged.
fn assert_invalid_tail(
    f: &Fixture,
    original: &Request,
    sequence: usize,
    record: &Recorded,
    declared_operations: usize,
    declared_revision: u64,
) {
    let (valid_operations, valid_revision) = counts(f);
    let mut db = f.open();
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    insert_fixture_fact(&tx, sequence.try_into().unwrap(), record);
    tx.execute(
        "UPDATE employer_exclusion_meta SET operations=?1,revision=?2",
        params![declared_operations as i64, declared_revision as i64],
    )
    .unwrap();
    tx.commit().unwrap();
    drop(db);

    let before = material(f.root.path());
    assert_eq!(f.check(original), Err(Unavailable));
    let called = Cell::new(false);
    assert_eq!(
        f.policy(
            original.evidence.source.0.as_u128(),
            original.evidence.employer.0.as_u128(),
            |evidence| {
                called.set(true);
                discovery(evidence)
            }
        ),
        Err(Unavailable)
    );
    assert!(
        !called.get(),
        "invalid tail disclosed partial policy evidence"
    );
    let new_request = f.request_for(800_000, f.goal(), Action::Open, 90_000, 99_000);
    let mut writer = f.open();
    let guard = f.review_guard(&writer, &new_request);
    assert_eq!(
        submit(&mut writer, &guard, &new_request, || at(6_000)),
        Err(Unavailable)
    );
    drop(writer);
    assert_eq!(material(f.root.path()), before);

    let mut db = f.open();
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    assert_eq!(
        tx.execute(
            "DELETE FROM employer_exclusion_events WHERE sequence=?1",
            [sequence as i64]
        )
        .unwrap(),
        1
    );
    tx.execute(
        "UPDATE employer_exclusion_meta SET operations=?1,revision=?2",
        params![valid_operations as i64, valid_revision as i64],
    )
    .unwrap();
    tx.commit().unwrap();
    drop(db);
    assert_eq!(counts(f), (valid_operations, valid_revision));
    assert!(matches!(f.check(original).unwrap(), Check::Recorded(_)));
}

#[test]
fn absolute_history_bound_accepts_every_original_closure_and_refuses_invalid_tails() {
    let f = Fixture::new();
    let openings = batch(&f, |db, ledger, custody| {
        (0..ORDINARY_LIMIT)
            .map(|number| {
                let company = 10_000 + number as u128;
                let source = 20_000 + number as u128;
                let scope = if number % 2 == 0 {
                    f.goal()
                } else {
                    Scope::ApplicantWide
                };
                let request = f.request_for(
                    100_000 + number as u128,
                    scope,
                    Action::Open,
                    company,
                    source,
                );
                append(db, ledger, custody, &request, || at(2_000)).unwrap();
                let decision = ledger.active[&request.decision_scope()];
                (request, decision)
            })
            .collect::<Vec<_>>()
    });
    let (original, original_id) = &openings[0];
    assert_eq!(counts(&f), (8_192, 8_192));
    assert_eq!(
        f.policy(20_000, 10_000, discovery).unwrap(),
        DiscoveryPolicy::Excluded
    );

    // Independently valid outcomes within an ordinary history are not
    // valid extensions after the normal allowance is exhausted.
    let duplicate = fixture_record(
        f.request_for(400_000, original.scope, Action::Open, 10_000, 20_000),
        Outcome::AlreadyExcluded(*original_id),
        8_192,
    );
    assert_invalid_tail(&f, original, 8_193, &duplicate, 8_193, 8_192);
    let new_opening = fixture_record(
        f.request_for(400_001, f.goal(), Action::Open, 50_000, 60_000),
        Outcome::Opened(DecisionId(id(900_000))),
        8_193,
    );
    assert_invalid_tail(&f, original, 8_193, &new_opening, 8_193, 8_193);
    let valid_closure = fixture_record(
        f.request_for(
            400_002,
            original.scope,
            Action::Close(*original_id),
            10_000,
            20_000,
        ),
        Outcome::Reinstated(*original_id),
        8_193,
    );
    // The same closure cannot be accepted at a broken sequence or with
    // missing/extra records relative to the declared count.
    assert_invalid_tail(&f, original, 8_194, &valid_closure, 8_194, 8_193);
    assert_invalid_tail(&f, original, 8_193, &valid_closure, 8_194, 8_193);
    assert_invalid_tail(&f, original, 8_193, &valid_closure, 8_192, 8_192);

    batch(&f, |db, ledger, custody| {
        for (number, (opening, decision)) in openings[..ORDINARY_LIMIT - 1].iter().enumerate() {
            let request = f.request_for(
                200_000 + number as u128,
                opening.scope,
                Action::Close(*decision),
                opening.evidence.employer.0.as_u128(),
                opening.evidence.source.0.as_u128(),
            );
            append(db, ledger, custody, &request, || at(3_000)).unwrap();
        }
        assert_eq!(ledger.active.len(), 1);
    });
    assert_eq!(counts(&f), (16_383, 16_383));

    // A plausible late row inside the absolute capacity is still invalid
    // when it does not consume an active original decision.
    let stale = fixture_record(
        f.request_for(
            400_003,
            original.scope,
            Action::Close(*original_id),
            10_000,
            20_000,
        ),
        Outcome::Superseded(*original_id),
        16_383,
    );
    assert_invalid_tail(&f, original, 16_384, &stale, 16_384, 16_383);

    let (last_opening, last_id) = openings.last().unwrap();
    let source = last_opening.evidence.source.0.as_u128();
    let company = last_opening.evidence.employer.0.as_u128();
    assert_eq!(
        f.policy(source, company, discovery).unwrap(),
        DiscoveryPolicy::Excluded
    );
    let last_closure = f.request_for(
        300_000,
        last_opening.scope,
        Action::Close(*last_id),
        company,
        source,
    );
    let last = f.submit(&last_closure, 4_000);
    assert_eq!(last.original.outcome, Outcome::Reinstated(*last_id));
    assert_eq!(last.original.revision, Revision(16_384));
    assert_eq!(counts(&f), (ABSOLUTE_LIMIT, 16_384));
    assert_eq!(
        f.policy(source, company, discovery).unwrap(),
        DiscoveryPolicy::Clear
    );
    replay(&f, &last_closure, &last);
    let before = material(f.root.path());
    let output = child(&f, "passive", &last_closure, Some(&last));
    assert!(output.status.success(), "{output:?}");
    assert_eq!(material(f.root.path()), before);
    let first = recorded(f.check(original).unwrap());
    assert_eq!(first.decision.original.request, *original);
    assert_eq!(first.decision.interval().closed(), Some(Revision(8_193)));

    denied_new_request(
        &f,
        &f.request_for(400_004, f.goal(), Action::Open, 50_000, 60_000),
    );
    denied_new_request(
        &f,
        &f.request_for(
            400_005,
            last_opening.scope,
            Action::Close(*last_id),
            company,
            source,
        ),
    );

    // An excess physical row is invalid even when the metadata still claims
    // the maximum. A declared count beyond that maximum is also unavailable.
    let excess = fixture_record(
        f.request_for(400_006, f.goal(), Action::Open, 50_000, 60_000),
        Outcome::Opened(DecisionId(id(900_001))),
        16_385,
    );
    assert_invalid_tail(&f, original, 16_385, &excess, ABSOLUTE_LIMIT, 16_384);
    assert_invalid_tail(&f, original, 16_385, &excess, ABSOLUTE_LIMIT + 1, 16_385);

    // Keep the original receipt limit as well as the operation limit.
    // The test owner first observes that ordinary schema enforcement refuses
    // an oversized receipt. Then simulate a damaged original with otherwise
    // matching compact and receipt digests to exercise bounded recovery.
    let mut oversized = encode(&last.original).unwrap();
    oversized.push_str(&" ".repeat(4_097 - oversized.len()));
    let db = f.open();
    assert!(
        db.execute(
            "UPDATE employer_exclusion_events SET record=?1 WHERE sequence=16384",
            [&oversized],
        )
        .is_err()
    );
    let receipt_hash = receipt_digest(&oversized);
    let fact_hash = fact_digest(16_384, Fact::from_record(&last.original), &receipt_hash).unwrap();
    db.execute_batch("PRAGMA ignore_check_constraints=ON")
        .unwrap();
    db.execute(
        "UPDATE employer_exclusion_events SET record=?1,receipt_digest=?2,fact_digest=?3
         WHERE sequence=16384",
        params![oversized, &receipt_hash[..], &fact_hash[..]],
    )
    .unwrap();
    drop(db);
    let before = material(f.root.path());
    assert_eq!(f.check(&last_closure), Err(Unavailable));
    assert_eq!(material(f.root.path()), before);
}

fn history_request(
    f: &Fixture,
    number: u128,
    scope: Scope,
    action: Action,
    company: u128,
    source: u128,
) -> Request {
    Request::review(
        RequestId(id(number)),
        f.custody.get(),
        &employer(company, source),
        SourceId(id(source)),
        "Shared synthetic employer label",
        scope,
        action,
    )
    .unwrap()
}

fn closed_intervals(
    f: &Fixture,
    number: u128,
    count: usize,
    scope: Scope,
    company: u128,
    source: u128,
) -> Vec<Interval> {
    batch(f, |db, ledger, custody| {
        (0..count)
            .map(|index| {
                let request = history_request(
                    f,
                    number + 2 * index as u128,
                    scope,
                    Action::Open,
                    company,
                    source,
                );
                let opened = Revision(ledger.revision + 1);
                append(db, ledger, custody, &request, || at(2_000)).unwrap();
                let decision = ledger.active[&request.decision_scope()];
                let closed = Revision(opened.0 + 1);
                let closure = history_request(
                    f,
                    number + 2 * index as u128 + 1,
                    scope,
                    Action::Close(decision),
                    company,
                    source,
                );
                append(db, ledger, custody, &closure, || at(2_001)).unwrap();
                Interval {
                    decision,
                    scope: request.decision_scope(),
                    opened,
                    closure: Some(Closure {
                        decision,
                        scope: request.decision_scope(),
                        revision: closed,
                    }),
                }
            })
            .collect()
    })
}

fn observed_history(f: &Fixture, company: u128, source: u128) -> (PolicyRead, [Vec<Interval>; 2]) {
    f.policy(source, company, |evidence| {
        let policy = *evidence.policy.unwrap();
        let history = evidence.history.unwrap();
        let scope = DecisionScope {
            owner: policy.entry.goal.owner,
            employer: EmployerId(id(company)),
            scope: Scope::ApplicantWide,
        };
        let applicant = covered(&history.applicant, &policy, scope).unwrap();
        let goal = covered(
            &history.goal,
            &policy,
            DecisionScope {
                scope: Scope::Goal(policy.entry.goal.goal),
                ..scope
            },
        )
        .unwrap();
        (policy, [applicant.to_vec(), goal.to_vec()])
    })
    .unwrap()
}

#[test]
fn shared_history_floor_follows_closures_and_preserves_a_long_lived_overlap() {
    for applicant_first in [false, true] {
        let f = Fixture::new();
        let opening = history_request(&f, 1_000, Scope::ApplicantWide, Action::Open, 31, 41);
        let applicant_id = decision(&f.submit(&opening, 2_000));
        let mut applicant = Interval {
            decision: applicant_id,
            scope: opening.decision_scope(),
            opened: Revision(1),
            closure: None,
        };
        // One applicant-wide interval crosses hundreds of completed goal
        // intervals. An ordering floor based on openings would discard it.
        let goal = closed_intervals(&f, 10_000, 268, f.goal(), 31, 41);
        let (policy, histories) = observed_history(&f, 31, 41);
        assert_eq!(
            (policy.floor, policy.current),
            (Revision(27), Revision(537))
        );
        assert_eq!(histories[0], vec![applicant]);
        assert_eq!(histories[1], goal[13..]);
        assert_eq!(
            f.policy(41, 31, discovery).unwrap(),
            DiscoveryPolicy::Excluded
        );

        let open_goal = history_request(&f, 20_000, f.goal(), Action::Open, 31, 41);
        let goal_id = decision(&f.submit(&open_goal, 3_000));
        let mut active_goal = Interval {
            decision: goal_id,
            scope: open_goal.decision_scope(),
            opened: Revision(538),
            closure: None,
        };
        let mut retained_goal = goal[14..].to_vec();
        retained_goal.push(active_goal);
        let (policy, histories) = observed_history(&f, 31, 41);
        assert_eq!(
            (policy.floor, policy.current),
            (Revision(29), Revision(538))
        );
        assert_eq!(histories, [vec![applicant], retained_goal.clone()]);

        let close_applicant = history_request(
            &f,
            20_001,
            Scope::ApplicantWide,
            Action::Close(applicant_id),
            31,
            41,
        );
        let close_goal = history_request(&f, 20_002, f.goal(), Action::Close(goal_id), 31, 41);
        let (first, last) = if applicant_first {
            (&close_applicant, &close_goal)
        } else {
            (&close_goal, &close_applicant)
        };
        f.submit(first, 3_001);
        assert_eq!(
            f.policy(41, 31, discovery).unwrap(),
            DiscoveryPolicy::Excluded
        );
        let (policy, _) = observed_history(&f, 31, 41);
        assert_eq!(
            (policy.floor, policy.current),
            (Revision(29), Revision(539))
        );
        f.submit(last, 3_002);
        applicant.closure = Some(Closure {
            decision: applicant_id,
            scope: applicant.scope,
            revision: Revision(if applicant_first { 539 } else { 540 }),
        });
        active_goal.closure = Some(Closure {
            decision: goal_id,
            scope: active_goal.scope,
            revision: Revision(if applicant_first { 540 } else { 539 }),
        });
        *retained_goal.last_mut().unwrap() = active_goal;
        let (policy, histories) = observed_history(&f, 31, 41);
        assert_eq!(
            (policy.floor, policy.current),
            (Revision(29), Revision(540))
        );
        assert_eq!(histories, [vec![applicant], retained_goal.clone()]);
        assert_eq!(f.policy(41, 31, discovery).unwrap(), DiscoveryPolicy::Clear);

        let original = original_proposal(&f, 31, 41);
        for revision in [Revision(28), Revision(29), Revision(30)] {
            let previous = ProposalStamp {
                original,
                lineage: policy.lineage,
                revision,
            };
            assert_eq!(queued_at(&f, previous, 31, 41), ProposalPolicy::Held);
        }
        let fresh_original = OriginalProposal {
            proposal: ProposalId(id(503)),
            authorization: AuthorizationId(id(504)),
            ..original
        };
        let fresh = fresh_stamp(&f, fresh_original, 31, 41);
        assert_eq!(fresh.revision, Revision(540));
        assert_eq!(queued_at(&f, fresh, 31, 41), ProposalPolicy::Clear);

        // These are actual committed requests in the same store. Neither a
        // different goal nor a verified namesake may advance our common floor.
        f.reenter(22, 201);
        let other_goal = closed_intervals(&f, 30_000, 4, f.goal(), 31, 41);
        let (policy, history) = observed_history(&f, 31, 41);
        assert_eq!((policy.floor, policy.current), (Revision(0), Revision(548)));
        assert_eq!(history, [vec![applicant], other_goal]);
        f.reenter(21, 202);
        let namesake = closed_intervals(&f, 40_000, 4, f.goal(), 32, 42);
        let (policy, history) = observed_history(&f, 32, 42);
        assert_eq!((policy.floor, policy.current), (Revision(0), Revision(556)));
        assert_eq!(history, [vec![], namesake]);
        let (policy, history) = observed_history(&f, 31, 41);
        assert_eq!(
            (policy.floor, policy.current),
            (Revision(29), Revision(556))
        );
        assert_eq!(history, [vec![applicant], retained_goal.clone()]);
        assert_eq!(queued_at(&f, fresh, 31, 41), ProposalPolicy::Clear);

        let later = history_request(&f, 50_000, f.goal(), Action::Open, 31, 41);
        let later_id = decision(&f.submit(&later, 4_000));
        assert_eq!(queued_at(&f, fresh, 31, 41), ProposalPolicy::Excluded);
        f.submit(
            &history_request(&f, 50_001, f.goal(), Action::Close(later_id), 31, 41),
            4_001,
        );
        let (policy, history) = observed_history(&f, 31, 41);
        assert_eq!(
            (policy.floor, policy.current),
            (Revision(31), Revision(558))
        );
        assert_eq!(history[0], vec![applicant]);
        assert_eq!(history[1][..254], retained_goal[1..]);
        assert_eq!(history[1].last().unwrap().opened, Revision(557));
        assert_eq!(history[1].last().unwrap().closed(), Some(Revision(558)));
        assert_eq!(
            queued_at(&f, fresh, 31, 41),
            ProposalPolicy::FreshProposalRequired
        );
        let new_original = OriginalProposal {
            proposal: ProposalId(id(505)),
            authorization: AuthorizationId(id(506)),
            ..original
        };
        let latest = fresh_stamp(&f, new_original, 31, 41);
        assert_eq!(latest.revision, Revision(558));
        assert_eq!(queued_at(&f, latest, 31, 41), ProposalPolicy::Clear);

        // A receipt that ended long before the common floor is still original
        // and recoverable from a new ordinary read-only process.
        let old_opening = Request::review(
            RequestId(id(10_000)),
            Custody {
                entry: entry(1, 21, 100),
                lineage: f.custody.get().lineage,
                availability: Availability::Established,
            },
            &employer(31, 41),
            SourceId(id(41)),
            "Shared synthetic employer label",
            f.goal(),
            Action::Open,
        )
        .unwrap();
        let old = recorded(f.check(&old_opening).unwrap());
        assert_eq!(old.decision.interval(), goal[0]);
        assert_eq!(old.original.committed_at, date(at(2_000)).unwrap());
        let before = material(f.root.path());
        let output = child(&f, "passive", &old_opening, Some(&old));
        assert!(output.status.success(), "{output:?}");
        assert_eq!(material(f.root.path()), before);
    }
}
