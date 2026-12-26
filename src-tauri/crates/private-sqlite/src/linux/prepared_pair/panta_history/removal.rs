//! Test-only removal and accounting on the exact held fourth layout.
use super::followup::{
    exact_first_membership, exact_later_membership, followup_change, settlement_fields,
};
use super::*;

#[derive(Clone)]
pub(crate) struct PantaFollowupForget {
    pub first: PantaFirstIdentity,
    pub header: Vec<u8>,
    pub links: Vec<PantaReviewedLink>,
    pub marker: [u8; 53],
}

#[derive(Clone)]
pub(crate) struct PantaReviewedLink {
    pub attempt: PantaLiveAttempt,
    pub disposition: PantaReviewedDisposition,
}

#[derive(Clone, Copy)]
pub(crate) enum PantaReviewedDisposition {
    InFlight,
    Finished(PantaOutcomeWitness),
    Retryable {
        outcome: PantaOutcomeWitness,
        retry_at: i64,
    },
}

#[derive(Clone)]
pub(crate) struct PantaLateSettlement {
    pub first: PantaFirstIdentity,
    pub marker: [u8; 53],
    // The domain projects this from the original admitted worker. A removed
    // history cannot recover the request's former metadata or authorise it.
    pub attempt: PantaLiveAttempt,
    pub observed: i64,
    pub accounting: PantaRemovedAccounting,
}

fn removal_writes(context: AuthContext<'_>) -> Authorization {
    if context.accessor.is_none()
        && context.database_name == Some("main")
        && matches!(
            context.action,
            AuthAction::Delete {
                table_name: "retained_outcomes"
                    | "retained_followup_outcomes"
                    | "retained_followups",
            } | AuthAction::Update {
                table_name: "retained_collections",
                column_name: "header" | "removed"
            }
        )
    {
        Authorization::Allow
    } else {
        domain_read(context)
    }
}

fn late_accounting_writes(context: AuthContext<'_>) -> Authorization {
    if context.accessor.is_none()
        && context.database_name == Some("main")
        && matches!(context.action, AuthAction::Update { .. })
    {
        modify(context)
    } else {
        domain_read(context)
    }
}

fn exact_marker(
    db: &Connection,
    first: &PantaFirstIdentity,
    marker: &[u8; 53],
) -> Result<(), PrivateStoreUnavailable> {
    require(valid_marker(marker))?;
    let matches: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM retained_collections WHERE collection=?1 AND removed=1 AND header=?2)",
        params![first.collection.to_string(), &marker[..]],
        |row| row.get(0),
    )?;
    require(matches)
}

fn exact_reviewed_outcome(
    db: &Connection,
    consent: Uuid,
    disposition: PantaReviewedDisposition,
) -> Result<usize, PrivateStoreUnavailable> {
    let (state, retry_at, outcome) = match disposition {
        PantaReviewedDisposition::InFlight => ("in_flight", 0, None),
        PantaReviewedDisposition::Finished(outcome) => ("finished", 0, Some(outcome)),
        PantaReviewedDisposition::Retryable { outcome, retry_at } => {
            ("retryable", retry_at, Some(outcome))
        }
    };
    let matches: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM attempts a
            LEFT JOIN retained_outcomes o ON o.consent=a.consent
            LEFT JOIN retained_followup_outcomes n ON n.consent=a.consent
            WHERE a.consent=?1 AND a.state=?2 AND a.retry_at=?3
              AND coalesce(o.observed,n.observed) IS ?4 AND coalesce(o.digest,n.digest) IS ?5)",
        params![
            consent.to_string(),
            state,
            retry_at,
            outcome.map(|o| o.observed),
            outcome.as_ref().map(|o| &o.digest[..])
        ],
        |row| row.get(0),
    )?;
    require(matches)?;
    Ok(usize::from(u8::from(outcome.is_some())))
}

fn check_review(
    db: &Connection,
    review: &PantaFollowupForget,
) -> Result<(usize, usize), PrivateStoreUnavailable> {
    require(
        valid_marker(&review.marker)
            && (1..=4).contains(&review.links.len())
            && (1..=4096).contains(&review.header.len()),
    )?;
    exact_first_membership(db, &review.first, false)?;
    let count: i64 = db.query_row(
        "SELECT count(*) FROM collection_attempts l JOIN retained_collections c ON c.collection=l.collection
         WHERE l.collection=?1 AND c.removed=0 AND c.header=?2",
        params![review.first.collection.to_string(), &review.header[..]],
        |row| row.get(0),
    )?;
    require(usize::try_from(count).ok() == Some(review.links.len()))?;
    let mut first_outcome = 0;
    let mut later_outcomes = 0;
    for (index, link) in review.links.iter().enumerate() {
        match (&link.attempt, index) {
            (PantaLiveAttempt::First, 0) => {
                first_outcome = exact_reviewed_outcome(db, review.first.consent, link.disposition)?;
            }
            (PantaLiveAttempt::Followup(read), 1..=3) if usize::from(read.ordinal) == index + 1 => {
                exact_later_membership(db, &review.first, read)?;
                later_outcomes += exact_reviewed_outcome(db, read.consent, link.disposition)?;
            }
            _ => return Err(UNAVAILABLE),
        }
    }
    Ok((first_outcome, later_outcomes))
}

pub(crate) fn forget_panta_followups_fixture<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    before: impl FnOnce(&PreparedRows<'_>) -> Result<PantaFollowupForget, PrivateStoreUnavailable>,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    followup_change(
        pair,
        guard,
        binding,
        |db, previous| {
            let review = before(&indexed_rows(db))?;
            let (first_outcome, later_outcomes) = check_review(db, &review)?;
            let collection = review.first.collection.to_string();
            db.authorizer(Some(removal_writes))?;
            require(
                db.execute(
                    "DELETE FROM retained_followup_outcomes WHERE consent IN
                (SELECT consent FROM collection_attempts WHERE collection=?1 AND ordinal>1)",
                    [&collection],
                )? == later_outcomes,
            )?;
            require(
                db.execute(
                    "DELETE FROM retained_followups WHERE consent IN
                (SELECT consent FROM collection_attempts WHERE collection=?1 AND ordinal>1)",
                    [&collection],
                )? == review.links.len() - 1,
            )?;
            require(
                db.execute(
                    "DELETE FROM retained_outcomes WHERE consent=?1",
                    [review.first.consent.to_string()],
                )? == first_outcome,
            )?;
            require(
                db.execute(
                    REPLACE_HEADER,
                    params![&review.marker[..], collection, &review.header[..]],
                )? == 1,
            )?;
            exact_marker(db, &review.first, &review.marker)?;
            Ok(previous)
        },
        after,
    )
}

fn exact_removed_later(
    db: &Connection,
    first: &PantaFirstIdentity,
    read: &PantaFollowupAttempt,
) -> Result<(), PrivateStoreUnavailable> {
    require(
        (2..=4).contains(&read.ordinal)
            && match read.page {
                1 => read.retry && read.requested_offset == 0,
                2 => (1..=5000).contains(&read.requested_offset),
                _ => false,
            },
    )?;
    let matches: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM collection_attempts l
         JOIN attempts a ON a.consent=l.consent
         JOIN collection_attempts p ON p.collection=l.collection AND p.ordinal=l.ordinal-1
         JOIN attempts prior ON prior.consent=p.consent
         WHERE l.collection=?1 AND a.brief=?2 AND a.state='in_flight'
           AND l.consent=?3 AND l.ordinal=?4 AND l.origin=?5 AND a.started=?6 AND a.operation=?7
           AND p.consent=?8
           AND ((?9=1 AND prior.state='retryable' AND prior.retry_at<9223372036854775807
                    AND prior.retry_at<=a.started AND prior.operation=a.operation)
                OR (?9=0 AND prior.state='finished' AND prior.operation<>a.operation)))",
        params![
            first.collection.to_string(),
            first.brief.to_string(),
            read.consent.to_string(),
            read.ordinal,
            &read.origin[..],
            read.started,
            &read.operation[..],
            read.predecessor.to_string(),
            read.retry
        ],
        |row| row.get(0),
    )?;
    require(matches)
}

pub(crate) fn settle_removed_panta_followup_fixture<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    before: impl FnOnce(&PreparedRows<'_>) -> Result<PantaLateSettlement, PrivateStoreUnavailable>,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    followup_change(
        pair,
        guard,
        binding,
        |db, previous| {
            let PantaLateSettlement {
                first,
                marker,
                attempt,
                observed,
                accounting,
            } = before(&indexed_rows(db))?;
            exact_marker(db, &first, &marker)?;
            let first_pending = exact_first_membership(db, &first, true)?;
            let (consent, started) = match attempt {
                PantaLiveAttempt::First if first_pending => (first.consent, first.started),
                PantaLiveAttempt::Followup(read) if !first_pending => {
                    exact_removed_later(db, &first, &read)?;
                    (read.consent, read.started)
                }
                _ => return Err(UNAVAILABLE),
            };
            require(observed >= previous.last && observed >= started)?;
            let (state, retry_at, hold_until) = settlement_fields(observed, accounting)?;
            db.authorizer(Some(late_accounting_writes))?;
            require(
                db.execute(
                    SETTLE_ATTEMPT,
                    params![state, retry_at, consent.to_string()],
                )? == 1,
            )?;
            require(db.execute(SETTLE_PROVIDER, params![observed, hold_until])? == 1)?;
            Ok(Clock {
                last: observed,
                hold: previous.hold.max(hold_until),
            })
        },
        after,
    )
}
