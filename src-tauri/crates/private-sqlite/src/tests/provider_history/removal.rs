use super::followup::{attempt, charge, finished, opened_first, settle};
use super::*;
use crate::linux::{
    PantaFollowupAttempt, PantaFollowupForget, PantaLateSettlement, PantaLiveAttempt,
    PantaReviewedDisposition, PantaReviewedLink, forget_panta_followups_fixture,
    settle_removed_panta_followup_fixture,
};

fn witness(observed: i64) -> PantaOutcomeWitness {
    PantaOutcomeWitness {
        observed,
        digest: RESPONSE_DIGEST,
    }
}

fn first_retryable(retry_at: i64) -> PantaRemovedAccounting {
    PantaRemovedAccounting::Retryable {
        retry_at,
        hold_until: retry_at,
    }
}

fn four_attempts() -> (Original, PantaFollowupForget, PantaFollowupAttempt) {
    let (store, first) = opened_first();
    let first_retry = attempt(2, first.consent, 1, true, 31);
    let next = attempt(3, first_retry.consent, 2, false, 32);
    let second_retry = attempt(4, next.consent, 2, true, 34);
    assert_eq!(
        settle(
            &store,
            &first,
            PantaLiveAttempt::First,
            30,
            first_retryable(31),
            |_| Ok(())
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    for (read, observed, accounting) in [
        (&first_retry, 31, finished()),
        (&next, 33, first_retryable(34)),
    ] {
        assert_eq!(
            charge(&store, &first, read, |_| Ok(())),
            PreparedPairResult::CommittedCandidate(())
        );
        assert_eq!(
            settle(
                &store,
                &first,
                PantaLiveAttempt::Followup(read.clone()),
                observed,
                accounting,
                |_| Ok(())
            ),
            PreparedPairResult::CommittedCandidate(())
        );
    }
    assert_eq!(
        charge(&store, &first, &second_retry, |_| Ok(())),
        PreparedPairResult::CommittedCandidate(())
    );
    let mut marker = [41; 53];
    marker[..5].copy_from_slice(b"\0KRF\x01");
    let reviewed = PantaFollowupForget {
        first,
        header: b"review".to_vec(),
        links: vec![
            PantaReviewedLink {
                attempt: PantaLiveAttempt::First,
                disposition: PantaReviewedDisposition::Retryable {
                    outcome: witness(30),
                    retry_at: 31,
                },
            },
            PantaReviewedLink {
                attempt: PantaLiveAttempt::Followup(first_retry),
                disposition: PantaReviewedDisposition::Finished(witness(31)),
            },
            PantaReviewedLink {
                attempt: PantaLiveAttempt::Followup(next),
                disposition: PantaReviewedDisposition::Retryable {
                    outcome: witness(33),
                    retry_at: 34,
                },
            },
            PantaReviewedLink {
                attempt: PantaLiveAttempt::Followup(second_retry.clone()),
                disposition: PantaReviewedDisposition::InFlight,
            },
        ],
        marker,
    };
    (store, reviewed, second_retry)
}

fn forget(
    store: &Original,
    reviewed: PantaFollowupForget,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<(), PrivateStoreUnavailable>,
) -> PreparedPairResult<()> {
    forget_panta_followups_fixture(
        store.pair(&store.journal(true)),
        &Current::default(),
        &BINDING,
        |rows| {
            assert!(rows.execute("DELETE FROM retained_followups", []).is_err());
            Ok(reviewed)
        },
        after,
    )
}

fn late(
    store: &Original,
    settled: PantaLateSettlement,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<(), PrivateStoreUnavailable>,
) -> PreparedPairResult<()> {
    settle_removed_panta_followup_fixture(
        store.pair(&store.journal(true)),
        &Current::default(),
        &BINDING,
        |_| Ok(settled),
        after,
    )
}

fn content(
    rows: &PreparedRows<'_>,
) -> Result<(i64, i64, i64, i64, i64, i64), PrivateStoreUnavailable> {
    Ok(rows.query_row(
        "SELECT removed, (SELECT count(*) FROM attempts), (SELECT count(*) FROM collection_attempts),
            (SELECT count(*) FROM retained_outcomes), (SELECT count(*) FROM retained_followups),
            (SELECT count(*) FROM retained_followup_outcomes) FROM retained_collections",
        [], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?,row.get(5)?)),
    )?)
}

fn opaque_attempts(rows: &PreparedRows<'_>) -> Result<Vec<String>, PrivateStoreUnavailable> {
    // The test compares untouched immutable accounting and link identities
    // without depending on the projection used by the mutation.
    (1..=4)
        .map(|ordinal| {
            Ok(rows.query_row(
                "SELECT a.consent||':'||a.brief||':'||hex(a.operation)||':'||a.started
            ||':'||l.collection||':'||l.ordinal||':'||hex(l.origin)
         FROM attempts a JOIN collection_attempts l ON a.consent=l.consent WHERE l.ordinal=?1",
                [ordinal],
                |row| row.get(0),
            )?)
        })
        .collect()
}

fn clock(rows: &PreparedRows<'_>) -> Result<(i64, i64, i64, i64), PrivateStoreUnavailable> {
    Ok(rows.query_row(
        "SELECT last_clock,hold_until,(SELECT count(*) FROM attempts WHERE state='in_flight'),
         (SELECT max(retry_at) FROM attempts) FROM provider",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    )?)
}

#[test]
fn settlement_winning_first_requires_a_fresh_complete_four_attempt_review() {
    let (store, mut review, final_attempt) = four_attempts();
    let opaque = read_followup_fixture(&store, opaque_attempts).unwrap();
    assert_eq!(
        settle(
            &store,
            &review.first,
            PantaLiveAttempt::Followup(final_attempt),
            35,
            finished(),
            |_| Ok(())
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    let before = main_bytes(&store);
    assert_eq!(
        forget(&store, review.clone(), |_| panic!(
            "old review erased a newly settled page"
        )),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), before);
    review.links[3].disposition = PantaReviewedDisposition::Finished(witness(35));
    for fault in [
        "shortened",
        "order",
        "header",
        "first-outcome",
        "late-metadata",
        "retry-clock",
    ] {
        let mut crossed = review.clone();
        match fault {
            "shortened" => {
                crossed.links.pop();
            }
            "order" => crossed.links.swap(1, 2),
            "header" => crossed.header.push(0),
            "first-outcome" => {
                crossed.links[0].disposition = PantaReviewedDisposition::Retryable {
                    outcome: PantaOutcomeWitness {
                        observed: 30,
                        digest: [0; 32],
                    },
                    retry_at: 31,
                }
            }
            "late-metadata" => match &mut crossed.links[3].attempt {
                PantaLiveAttempt::Followup(read) => read.requested_offset += 1,
                PantaLiveAttempt::First => unreachable!(),
            },
            "retry-clock" => {
                crossed.links[2].disposition = PantaReviewedDisposition::Retryable {
                    outcome: witness(33),
                    retry_at: 99,
                }
            }
            _ => unreachable!(),
        }
        assert_eq!(
            forget(&store, crossed, |_| panic!(
                "incomplete review reached changed rows"
            )),
            PreparedPairResult::RolledBack,
            "{fault}"
        );
        assert_eq!(main_bytes(&store), before, "{fault}");
    }
    assert_eq!(
        forget(&store, review.clone(), |rows| {
            assert_eq!(content(rows)?, (1, 4, 4, 0, 0, 0));
            Err(PrivateStoreUnavailable)
        }),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), before);
    assert_eq!(
        read_followup_fixture(&store, content).unwrap(),
        (0, 4, 4, 1, 3, 3)
    );
    assert_eq!(
        forget(&store, review.clone(), |_| Ok(())),
        PreparedPairResult::CommittedCandidate(())
    );
    let removed = main_bytes(&store);
    assert_eq!(
        forget(&store, review, |_| panic!("same review was reused")),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), removed);
    assert_eq!(
        read_followup_fixture(&store, content).unwrap(),
        (1, 4, 4, 0, 0, 0)
    );
    assert_eq!(
        read_followup_fixture(&store, opaque_attempts).unwrap(),
        opaque
    );
    assert_eq!(
        read_followup_fixture(&store, clock).unwrap(),
        (35, 34, 0, 34)
    );
}

#[test]
fn removal_winning_first_only_settles_the_original_opaque_outstanding_attempt() {
    let (store, review, read) = four_attempts();
    let opaque = read_followup_fixture(&store, opaque_attempts).unwrap();
    assert_eq!(
        forget(&store, review.clone(), |_| Ok(())),
        PreparedPairResult::CommittedCandidate(())
    );
    assert_eq!(
        read_followup_fixture(&store, clock).unwrap(),
        (34, 34, 1, 34)
    );
    let previous = main_bytes(&store);
    let late_response = PantaLateSettlement {
        first: review.first.clone(),
        marker: review.marker,
        attempt: PantaLiveAttempt::Followup(read.clone()),
        observed: 35,
        accounting: first_retryable(72),
    };
    for fault in [
        "original",
        "marker",
        "older",
        "owner",
        "clock",
        "predecessor",
    ] {
        let mut wrong = late_response.clone();
        match fault {
            "original" => wrong.first.consent = Uuid::new_v4(),
            "marker" => wrong.marker[52] ^= 1,
            "older" => wrong.attempt = review.links[2].attempt.clone(),
            "owner" => {
                let mut other = read.clone();
                other.origin = [9; 32];
                wrong.attempt = PantaLiveAttempt::Followup(other);
            }
            "clock" => wrong.observed = 33,
            "predecessor" => {
                let mut other = read.clone();
                other.predecessor = review.first.consent;
                wrong.attempt = PantaLiveAttempt::Followup(other);
            }
            _ => unreachable!(),
        }
        assert_eq!(
            late(&store, wrong, |_| panic!(
                "a crossed removed charge settled"
            )),
            PreparedPairResult::RolledBack,
            "{fault}"
        );
        assert_eq!(main_bytes(&store), previous, "{fault}");
    }
    let missing_worker = Cell::new(false);
    assert_eq!(
        settle_removed_panta_followup_fixture(
            store.pair(&store.journal(true)),
            &Current::default(),
            &BINDING,
            |rows| {
                assert_eq!(content(rows)?, (1, 4, 4, 0, 0, 0));
                missing_worker.set(true);
                Err(PrivateStoreUnavailable)
            },
            |_| panic!("removed state substituted for worker evidence")
        ),
        PreparedPairResult::<()>::RolledBack
    );
    assert!(missing_worker.get());
    assert_eq!(main_bytes(&store), previous);
    assert_eq!(
        late(&store, late_response.clone(), |rows| {
            assert_eq!(clock(rows)?, (35, 72, 0, 72));
            assert_eq!(content(rows)?, (1, 4, 4, 0, 0, 0));
            Err(PrivateStoreUnavailable)
        }),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), previous);
    assert_eq!(
        late(&store, late_response.clone(), |_| Ok(())),
        PreparedPairResult::CommittedCandidate(())
    );
    let committed = main_bytes(&store);
    assert_eq!(
        late(&store, late_response, |_| panic!(
            "late settlement replayed"
        )),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), committed);
    assert_eq!(
        read_followup_fixture(&store, clock).unwrap(),
        (35, 72, 0, 72)
    );
    assert_eq!(
        read_followup_fixture(&store, opaque_attempts).unwrap(),
        opaque
    );
    assert_eq!(
        read_followup_fixture(&store, content).unwrap(),
        (1, 4, 4, 0, 0, 0)
    );
}

#[test]
fn a_racing_retry_invalidates_review_and_removed_original_has_only_accounting() {
    let (store, first) = opened_first();
    let mut marker = [41; 53];
    marker[..5].copy_from_slice(b"\0KRF\x01");
    let mut reviewed = PantaFollowupForget {
        first,
        header: b"review".to_vec(),
        links: vec![PantaReviewedLink {
            attempt: PantaLiveAttempt::First,
            disposition: PantaReviewedDisposition::InFlight,
        }],
        marker,
    };
    assert_eq!(
        settle(
            &store,
            &reviewed.first,
            PantaLiveAttempt::First,
            30,
            first_retryable(31),
            |_| Ok(())
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    reviewed.links[0].disposition = PantaReviewedDisposition::Retryable {
        outcome: witness(30),
        retry_at: 31,
    };
    let retry = attempt(2, reviewed.first.consent, 1, true, 31);
    assert_eq!(
        charge(&store, &reviewed.first, &retry, |_| Ok(())),
        PreparedPairResult::CommittedCandidate(())
    );
    let before = main_bytes(&store);
    assert_eq!(
        forget(&store, reviewed.clone(), |_| panic!(
            "new retry was missed by review"
        )),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), before);
    reviewed.links.push(PantaReviewedLink {
        attempt: PantaLiveAttempt::Followup(retry),
        disposition: PantaReviewedDisposition::InFlight,
    });
    assert_eq!(
        forget(&store, reviewed, |_| Ok(())),
        PreparedPairResult::CommittedCandidate(())
    );
    assert_eq!(
        read_followup_fixture(&store, content).unwrap(),
        (1, 2, 2, 0, 0, 0)
    );

    let (store, first) = opened_first();
    let reviewed = PantaFollowupForget {
        first: first.clone(),
        header: b"review".to_vec(),
        links: vec![PantaReviewedLink {
            attempt: PantaLiveAttempt::First,
            disposition: PantaReviewedDisposition::InFlight,
        }],
        marker,
    };
    assert_eq!(
        forget(&store, reviewed, |_| Ok(())),
        PreparedPairResult::CommittedCandidate(())
    );
    assert_eq!(
        late(
            &store,
            PantaLateSettlement {
                first,
                marker,
                attempt: PantaLiveAttempt::First,
                observed: 30,
                accounting: first_retryable(42)
            },
            |_| Ok(())
        ),
        PreparedPairResult::CommittedCandidate(())
    );
    assert_eq!(
        read_followup_fixture(&store, content).unwrap(),
        (1, 1, 1, 0, 0, 0)
    );
    assert_eq!(
        read_followup_fixture(&store, clock).unwrap(),
        (30, 42, 0, 42)
    );
}

#[test]
fn disputed_close_leaves_the_original_removed_state_for_an_independent_check() {
    let (store, review, read) = four_attempts();
    let owner = Current {
        refuse_close: true,
        ..Current::default()
    };
    let proposed = Cell::new(false);
    assert_eq!(
        forget_panta_followups_fixture(
            store.pair(&store.journal(true)),
            &owner,
            &BINDING,
            |_| Ok(review.clone()),
            |rows| {
                assert_eq!(content(rows)?, (1, 4, 4, 0, 0, 0));
                proposed.set(true);
                Ok(())
            },
        ),
        PreparedPairResult::CheckOriginal
    );
    assert!(proposed.get());
    let committed = main_bytes(&store);
    assert_eq!(
        read_followup_fixture(&store, content).unwrap(),
        (1, 4, 4, 0, 0, 0)
    );
    assert_eq!(
        forget(&store, review.clone(), |_| panic!(
            "disputed removal was repeated"
        )),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), committed);

    let settlement = PantaLateSettlement {
        first: review.first,
        marker: review.marker,
        attempt: PantaLiveAttempt::Followup(read),
        observed: 35,
        accounting: first_retryable(72),
    };
    let owner = Current {
        refuse_close: true,
        ..Current::default()
    };
    assert_eq!(
        settle_removed_panta_followup_fixture(
            store.pair(&store.journal(true)),
            &owner,
            &BINDING,
            |_| Ok(settlement.clone()),
            |_| Ok(()),
        ),
        PreparedPairResult::CheckOriginal
    );
    assert_eq!(
        read_followup_fixture(&store, clock).unwrap(),
        (35, 72, 0, 72)
    );
    let settled = main_bytes(&store);
    assert_eq!(
        late(&store, settlement, |_| panic!(
            "disputed accounting was repeated"
        )),
        PreparedPairResult::RolledBack
    );
    assert_eq!(main_bytes(&store), settled);
}
