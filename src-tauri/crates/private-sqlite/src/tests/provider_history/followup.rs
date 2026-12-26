use super::*;
use crate::linux::{
    PantaFollowupAttempt, PantaFollowupCharge, PantaLiveAttempt, PantaLiveSettlement,
    charge_panta_followup_fixture, settle_panta_live_fixture,
};

pub(super) fn opened_first() -> (Original, PantaFirstIdentity) {
    let (store, consent) = funded_followup_fixture();
    let first = read_followup_fixture(&store, |rows| {
        let (goal, collection, brief) = rows.query_row(
            "SELECT goal,collection,brief FROM retained_collections",
            [],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )?;
        Ok(PantaFirstIdentity {
            goal: Uuid::parse_str(&goal).unwrap(),
            collection: Uuid::parse_str(&collection).unwrap(),
            brief: Uuid::parse_str(&brief).unwrap(),
            consent,
            started: 29,
            operation: [4; 32],
            origin: [5; 32],
        })
    })
    .unwrap();
    (store, first)
}

pub(super) fn finished() -> PantaRemovedAccounting {
    PantaRemovedAccounting::Finished { hold_until: 0 }
}

pub(super) fn attempt(
    ordinal: u8,
    predecessor: Uuid,
    page: u8,
    retry: bool,
    started: i64,
) -> PantaFollowupAttempt {
    PantaFollowupAttempt {
        consent: Uuid::new_v4(),
        ordinal,
        started,
        operation: if page == 1 { [4; 32] } else { [6; 32] },
        origin: [ordinal; 32],
        predecessor,
        predecessor_digest: RESPONSE_DIGEST,
        page,
        requested_offset: if page == 1 { 0 } else { 7 },
        retry,
    }
}

pub(super) fn charge(
    store: &Original,
    first: &PantaFirstIdentity,
    attempt: &PantaFollowupAttempt,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<(), PrivateStoreUnavailable>,
) -> PreparedPairResult<()> {
    charge_panta_followup_fixture(
        store.pair(&store.journal(true)),
        &Current::default(),
        &BINDING,
        |rows| {
            assert!(rows.execute("DELETE FROM retained_followups", []).is_err());
            Ok(PantaFollowupCharge {
                first: first.clone(),
                attempt: attempt.clone(),
            })
        },
        after,
    )
}

pub(super) fn settle(
    store: &Original,
    first: &PantaFirstIdentity,
    attempt: PantaLiveAttempt,
    observed: i64,
    accounting: PantaRemovedAccounting,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<(), PrivateStoreUnavailable>,
) -> PreparedPairResult<()> {
    settle_panta_live_fixture(
        store.pair(&store.journal(true)),
        &Current::default(),
        &BINDING,
        |_| {
            Ok(PantaLiveSettlement {
                first: first.clone(),
                attempt,
                observed,
                accounting,
                outcome: RESPONSE.to_vec(),
                digest: RESPONSE_DIGEST,
            })
        },
        after,
    )
}

fn accounting(store: &Original) -> (i64, i64, i64, i64, i64, i64) {
    read_followup_fixture(store, |rows| {
        Ok(rows.query_row(
            "SELECT last_clock,hold_until,(SELECT count(*) FROM attempts),
                (SELECT count(*) FROM attempts WHERE state='in_flight'),
                (SELECT count(*) FROM retained_outcomes),
                (SELECT count(*) FROM retained_followup_outcomes) FROM provider",
            [],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                ))
            },
        )?)
    })
    .unwrap()
}

fn retryable(at: i64, hold_until: i64) -> PantaRemovedAccounting {
    PantaRemovedAccounting::Retryable {
        retry_at: at,
        hold_until,
    }
}

#[test]
fn the_held_pair_commits_both_retry_orders_and_never_charges_twice() {
    for retry_first in [false, true] {
        let (store, first) = opened_first();
        assert_eq!(
            settle(
                &store,
                &first,
                PantaLiveAttempt::First,
                30,
                if retry_first {
                    retryable(32, 32)
                } else {
                    finished()
                },
                |_| Ok(())
            ),
            PreparedPairResult::CommittedCandidate(())
        );
        let mut previous = first.consent;
        let mut ordinal = 2;
        if retry_first {
            let retry = attempt(ordinal, previous, 1, true, 32);
            assert_eq!(
                charge(&store, &first, &retry, |_| Ok(())),
                PreparedPairResult::CommittedCandidate(())
            );
            assert_eq!(
                settle(
                    &store,
                    &first,
                    PantaLiveAttempt::Followup(retry.clone()),
                    32,
                    finished(),
                    |_| Ok(())
                ),
                PreparedPairResult::CommittedCandidate(())
            );
            previous = retry.consent;
            ordinal += 1;
        }
        let next = attempt(ordinal, previous, 2, false, 33);
        assert_eq!(
            charge(&store, &first, &next, |rows| {
                assert!(
                    rows.query_row(
                        "SELECT requested_offset FROM retained_followups WHERE consent=?1",
                        [next.consent.to_string()],
                        |row| row.get::<_, u16>(0)
                    )
                    .is_ok_and(|offset| offset == 7)
                );
                Ok(())
            }),
            PreparedPairResult::CommittedCandidate(())
        );
        let in_flight = accounting(&store);
        let before = main_bytes(&store);
        assert_eq!(
            charge(&store, &first, &next, |_| panic!(
                "duplicate became chargeable"
            )),
            PreparedPairResult::RolledBack
        );
        assert_eq!(main_bytes(&store), before);
        assert_eq!(accounting(&store), in_flight);
        assert_eq!(
            settle(
                &store,
                &first,
                PantaLiveAttempt::Followup(next.clone()),
                34,
                retryable(35, 0),
                |_| Ok(())
            ),
            PreparedPairResult::CommittedCandidate(())
        );
        let last = attempt(ordinal + 1, next.consent, 2, true, 35);
        assert_eq!(
            charge(&store, &first, &last, |_| Ok(())),
            PreparedPairResult::CommittedCandidate(())
        );
        assert_eq!(
            settle(
                &store,
                &first,
                PantaLiveAttempt::Followup(last.clone()),
                36,
                finished(),
                |_| Ok(())
            ),
            PreparedPairResult::CommittedCandidate(())
        );
        assert_eq!(
            accounting(&store),
            (
                36,
                if retry_first { 32 } else { 0 },
                i64::from(last.ordinal),
                0,
                1,
                i64::from(last.ordinal - 1)
            )
        );
        let before = main_bytes(&store);
        assert_eq!(
            settle(
                &store,
                &first,
                PantaLiveAttempt::Followup(last),
                36,
                finished(),
                |_| panic!("replayed settlement")
            ),
            PreparedPairResult::RolledBack
        );
        assert_eq!(main_bytes(&store), before);
        require_original_v3_refuses(&store);
    }
}

#[test]
fn stale_and_refused_changes_preserve_the_original_cold_account_and_outcome() {
    let (store, first) = opened_first();
    let candidate = attempt(2, first.consent, 2, false, 31);
    assert_eq!(
        charge(&store, &first, &candidate, |_| panic!(
            "in-flight predecessor authorized a debit"
        )),
        PreparedPairResult::RolledBack
    );
    assert_eq!(
        settle(
            &store,
            &first,
            PantaLiveAttempt::First,
            31,
            finished(),
            |_| Ok(())
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    let before = main_bytes(&store);
    let initial = accounting(&store);
    let mut stale = candidate.clone();
    stale.predecessor_digest = [0; 32];
    let mut gap = candidate.clone();
    gap.ordinal = 3;
    let mut wrong_operation = candidate.clone();
    wrong_operation.operation = first.operation;
    let mut regressed = candidate.clone();
    regressed.started = 30;
    for invalid in [stale, gap, wrong_operation, regressed] {
        assert_eq!(
            charge(&store, &first, &invalid, |_| panic!(
                "invalid charge mutated rows"
            )),
            PreparedPairResult::RolledBack
        );
        assert_eq!(main_bytes(&store), before);
        assert_eq!(accounting(&store), initial);
    }
    let reached = Cell::new(false);
    assert_eq!(
        charge(&store, &first, &candidate, |rows| {
            assert_eq!(
                rows.query_row("SELECT count(*) FROM retained_followups", [], |row| row
                    .get::<_, i64>(0))?,
                1
            );
            reached.set(true);
            Err(PrivateStoreUnavailable)
        }),
        PreparedPairResult::RolledBack
    );
    assert!(reached.get());
    assert_eq!(main_bytes(&store), before);
    assert_eq!(accounting(&store), initial);
    assert_eq!(
        charge(&store, &first, &candidate, |_| Ok(())),
        PreparedPairResult::CommittedCandidate(())
    );
    let after_charge = main_bytes(&store);
    let mut crossed = candidate.clone();
    crossed.origin = [9; 32];
    assert_eq!(
        settle(
            &store,
            &first,
            PantaLiveAttempt::Followup(crossed),
            32,
            finished(),
            |_| panic!("different native charge published a result")
        ),
        PreparedPairResult::RolledBack
    );
    assert_eq!(
        settle(
            &store,
            &first,
            PantaLiveAttempt::Followup(candidate),
            32,
            finished(),
            |rows| {
                assert_eq!(
                    rows.query_row(
                        "SELECT count(*) FROM retained_followup_outcomes",
                        [],
                        |row| row.get::<_, i64>(0)
                    )?,
                    1
                );
                Err(PrivateStoreUnavailable)
            }
        ),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), after_charge);
    assert_eq!(accounting(&store), (31, 0, 2, 1, 1, 0));
}
