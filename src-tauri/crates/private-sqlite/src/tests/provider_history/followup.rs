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

fn cold_refusal(store: &Original, fault: &str) {
    let before = original_pair_bytes(store);
    assert!(
        read_followup_fixture(store, |_| -> Result<(), _> {
            panic!("damaged original was released for {fault}")
        })
        .is_err()
    );
    let owner = Current::default();
    assert!(!matches!(
        charge_panta_followup_fixture(
            store.pair(&store.journal(true)),
            &owner,
            &BINDING,
            |_| panic!("damaged pair reached the domain callback"),
            |_| Ok(())
        ),
        PreparedPairResult::CommittedCandidate(())
    ));
    assert!(!owner.used.get());
    assert_eq!(original_pair_bytes(store), before);
}

fn ordinary(db: &Connection, brief: Uuid, op: u8, started: i64, state: &str, retry_at: i64) {
    db.execute(
        "INSERT INTO attempts VALUES (?1,?2,?3,?4,?5,?6,3)",
        params![
            Uuid::new_v4().to_string(),
            brief.to_string(),
            &[op; 32][..],
            started,
            state,
            retry_at
        ],
    )
    .unwrap();
}

#[test]
fn the_shared_minute_and_operation_limits_include_ordinary_reads_and_retries() {
    let (store, first) = opened_first();
    assert_eq!(
        settle(
            &store,
            &first,
            PantaLiveAttempt::First,
            30,
            finished(),
            |_| Ok(())
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    edit_between_visits(&store, |db| {
        let ordinary_brief = Uuid::new_v4();
        ordinary(db, ordinary_brief, 42, 30, "retryable", 31);
        ordinary(db, ordinary_brief, 42, 31, "finished", 0);
        for started in 32..=34 {
            ordinary(db, Uuid::new_v4(), 42, started, "finished", 0);
        }
        db.execute("UPDATE provider SET last_clock=34", []).unwrap();
    });
    let edge = attempt(2, first.consent, 2, false, 60029);
    let next = attempt(2, first.consent, 2, false, 60030);
    let before = main_bytes(&store);
    assert_eq!(
        charge(&store, &first, &edge, |_| panic!(
            "earliest debit is still in the minute"
        )),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), before);
    assert_eq!(accounting(&store), (34, 0, 6, 0, 1, 0));
    assert_eq!(
        charge(&store, &first, &next, |_| Ok(())),
        PreparedPairResult::CommittedCandidate(())
    );
    assert_eq!(accounting(&store), (60030, 0, 7, 1, 1, 0));

    let (store, first) = opened_first();
    assert_eq!(
        settle(
            &store,
            &first,
            PantaLiveAttempt::First,
            30,
            finished(),
            |_| Ok(())
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    edit_between_visits(&store, |db| {
        ordinary(db, first.brief, 7, 30, "retryable", 31);
        ordinary(db, first.brief, 7, 31, "finished", 0);
        db.execute("UPDATE provider SET last_clock=31", []).unwrap();
    });
    let next = attempt(2, first.consent, 2, false, 32);
    let before = main_bytes(&store);
    assert_eq!(
        charge(&store, &first, &next, |_| panic!(
            "an ordinary detail used the other operation"
        )),
        PreparedPairResult::RolledBack
    );
    let mut impersonator = next;
    impersonator.operation = [7; 32];
    assert_eq!(
        charge(&store, &first, &impersonator, |_| panic!(
            "an ordinary debit became a retained one"
        )),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), before);
    assert_eq!(accounting(&store), (31, 0, 3, 0, 1, 0));
}

#[test]
fn v4_refuses_crossed_or_damaged_later_links_and_outcomes() {
    for fault in [
        "gap",
        "brief",
        "predecessor",
        "digest",
        "missing",
        "retry",
        "operation",
        "wrong-table",
        "oversize",
        "oversize-first",
        "empty",
        "format",
        "digest-length",
        "orphan",
    ] {
        let (store, first) = opened_first();
        assert_eq!(
            settle(
                &store,
                &first,
                PantaLiveAttempt::First,
                30,
                finished(),
                |_| Ok(())
            ),
            PreparedPairResult::CommittedCandidate(())
        );
        let next = attempt(2, first.consent, 2, false, 31);
        assert_eq!(
            charge(&store, &first, &next, |_| Ok(())),
            PreparedPairResult::CommittedCandidate(())
        );
        assert_eq!(
            settle(
                &store,
                &first,
                PantaLiveAttempt::Followup(next.clone()),
                32,
                finished(),
                |_| Ok(())
            ),
            PreparedPairResult::CommittedCandidate(())
        );
        edit_between_visits(&store, |db| {
            let consent = next.consent.to_string();
            let changed = match fault {
                "gap" => db.execute("UPDATE collection_attempts SET ordinal=3 WHERE consent=?1", [&consent]),
                "brief" => db.execute("UPDATE attempts SET brief=?2 WHERE consent=?1", params![consent, Uuid::new_v4().to_string()]),
                "predecessor" => db.execute("UPDATE retained_followups SET predecessor=consent WHERE consent=?1", [&consent]),
                "digest" => db.execute("UPDATE retained_followups SET predecessor_digest=zeroblob(32) WHERE consent=?1", [&consent]),
                "missing" => {
                    db.execute("DELETE FROM retained_followup_outcomes WHERE consent=?1", [&consent]).unwrap();
                    db.execute("DELETE FROM retained_followups WHERE consent=?1", [&consent])
                }
                "retry" => db.execute("UPDATE retained_followups SET retry=1 WHERE consent=?1", [&consent]),
                "operation" => db.execute("UPDATE attempts SET operation=?2 WHERE consent=?1", params![consent, &first.operation[..]]),
                "wrong-table" => db.execute("INSERT INTO retained_outcomes VALUES (?1,1,32,?2,?3)", params![consent, RESPONSE, &RESPONSE_DIGEST[..]]),
                "oversize" | "oversize-first" | "empty" | "format" | "digest-length" => {
                    db.execute_batch("PRAGMA ignore_check_constraints=ON").unwrap();
                    match fault {
                        "oversize-first" => db.execute("UPDATE retained_outcomes SET outcome=zeroblob(65537) WHERE consent=?1", [first.consent.to_string()]),
                        "empty" => db.execute("UPDATE retained_followup_outcomes SET outcome=zeroblob(0) WHERE consent=?1", [&consent]),
                        "format" => db.execute("UPDATE retained_followup_outcomes SET format=1 WHERE consent=?1", [&consent]),
                        "digest-length" => db.execute("UPDATE retained_followup_outcomes SET digest=zeroblob(31) WHERE consent=?1", [&consent]),
                        _ => db.execute("UPDATE retained_followup_outcomes SET outcome=zeroblob(65537) WHERE consent=?1", [&consent]),
                    }
                }
                "orphan" => {
                    db.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
                    db.execute("DELETE FROM collection_attempts WHERE consent=?1", [&consent])
                }
                _ => unreachable!(),
            }.unwrap();
            assert_eq!(changed, 1, "the synthetic {fault} change missed its row");
        });
        cold_refusal(&store, fault);
    }
}

#[test]
fn removed_chains_keep_only_contiguous_opaque_links_and_original_accounting() {
    let (store, first) = opened_first();
    assert_eq!(
        settle(
            &store,
            &first,
            PantaLiveAttempt::First,
            30,
            finished(),
            |_| Ok(())
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    let next = attempt(2, first.consent, 2, false, 31);
    assert_eq!(
        charge(&store, &first, &next, |_| Ok(())),
        PreparedPairResult::CommittedCandidate(())
    );
    edit_between_visits(&store, |db| {
        let mut marker = [1u8; 53];
        marker[..5].copy_from_slice(b"\0KRF\x01");
        db.execute_batch("DELETE FROM retained_followups; DELETE FROM retained_outcomes;")
            .unwrap();
        db.execute(
            "UPDATE retained_collections SET removed=1,header=?1",
            [&marker[..]],
        )
        .unwrap();
    });
    assert_eq!(accounting(&store), (31, 0, 2, 1, 0, 0));
    let before = main_bytes(&store);
    assert_eq!(
        settle(
            &store,
            &first,
            PantaLiveAttempt::Followup(next),
            32,
            finished(),
            |_| panic!("the live settlement tried to restore removed evidence")
        ),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), before);
    edit_between_visits(&store, |db| raw_outcome(db, first.consent));
    cold_refusal(&store, "removed-outcome");
}

#[test]
fn retry_and_provider_hold_refuse_before_the_exact_edge_without_writing() {
    for retry_at in [33, i64::MAX] {
        let (store, first) = opened_first();
        assert_eq!(
            settle(
                &store,
                &first,
                PantaLiveAttempt::First,
                30,
                retryable(retry_at, 0),
                |_| Ok(())
            ),
            PreparedPairResult::CommittedCandidate(())
        );
        edit_between_visits(&store, |db| {
            db.execute("UPDATE provider SET hold_until=35", []).unwrap();
        });
        let before = main_bytes(&store);
        for started in [32, 33, 34] {
            let early = attempt(2, first.consent, 1, true, started);
            assert_eq!(
                charge(&store, &first, &early, |_| panic!(
                    "ineligible retry charged"
                )),
                PreparedPairResult::RolledBack
            );
            assert_eq!(main_bytes(&store), before);
        }
        let edge = attempt(2, first.consent, 1, true, 35);
        if retry_at == i64::MAX {
            assert_eq!(
                charge(&store, &first, &edge, |_| panic!(
                    "indefinite response retried"
                )),
                PreparedPairResult::RolledBack
            );
            assert_eq!(main_bytes(&store), before);
            assert_eq!(accounting(&store), (30, 35, 1, 0, 1, 0));
        } else {
            assert_eq!(
                charge(&store, &first, &edge, |_| Ok(())),
                PreparedPairResult::CommittedCandidate(())
            );
            assert_eq!(accounting(&store), (35, 35, 2, 1, 1, 0));
        }
    }
}

#[test]
fn competing_claim_cannot_admit_another_debit_while_the_original_writer_holds_the_pair() {
    use std::{sync::mpsc::sync_channel, thread, time::Duration};

    let (store, first) = opened_first();
    assert_eq!(
        settle(
            &store,
            &first,
            PantaLiveAttempt::First,
            30,
            finished(),
            |_| Ok(())
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    let winner = attempt(2, first.consent, 2, false, 31);
    let rival = attempt(2, first.consent, 2, false, 31);
    let (start, go) = sync_channel(1);
    let (finished, result) = sync_channel(1);
    thread::scope(|scope| {
        let store_ref = &store;
        let first_ref = &first;
        scope.spawn(move || {
            if go.recv_timeout(Duration::from_secs(5)).is_ok() {
                let rival = charge(store_ref, first_ref, &rival, |_| Ok(()));
                let _ = finished.send(rival);
            }
        });
        let winner_result = charge(&store, &first, &winner, |_| {
            start.send(()).map_err(|_| PrivateStoreUnavailable)?;
            let rival = result
                .recv_timeout(Duration::from_secs(5))
                .map_err(|_| PrivateStoreUnavailable)?;
            assert!(!matches!(rival, PreparedPairResult::CommittedCandidate(())));
            Ok(())
        });
        drop(start);
        assert_eq!(winner_result, PreparedPairResult::CommittedCandidate(()));
    });
    read_followup_fixture(&store, |rows| {
        let actual: String =
            rows.query_row("SELECT consent FROM retained_followups", [], |row| {
                row.get(0)
            })?;
        assert_eq!(actual, winner.consent.to_string());
        Ok(())
    })
    .unwrap();
    assert_eq!(accounting(&store), (31, 0, 2, 1, 1, 0));
}
