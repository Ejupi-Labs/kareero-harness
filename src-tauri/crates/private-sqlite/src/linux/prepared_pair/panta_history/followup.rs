//! Test-only typed changes on the exact fourth provider layout.
use super::*;

#[derive(Clone, Debug)]
pub(crate) struct PantaFollowupAttempt {
    pub consent: Uuid,
    pub ordinal: u8,
    pub started: i64,
    pub operation: [u8; 32],
    pub origin: [u8; 32],
    pub predecessor: Uuid,
    pub predecessor_digest: [u8; 32],
    pub page: u8,
    pub requested_offset: u16,
    pub retry: bool,
}

pub(crate) struct PantaFollowupCharge {
    pub first: PantaFirstIdentity,
    pub attempt: PantaFollowupAttempt,
}

#[derive(Clone)]
pub(crate) enum PantaLiveAttempt {
    First,
    Followup(PantaFollowupAttempt),
}

pub(crate) struct PantaLiveSettlement {
    pub first: PantaFirstIdentity,
    pub attempt: PantaLiveAttempt,
    pub observed: i64,
    pub accounting: PantaRemovedAccounting,
    pub outcome: Vec<u8>,
    pub digest: [u8; 32],
}

pub(super) fn validate(db: &Connection, last: i64) -> Result<(), PrivateStoreUnavailable> {
    // All payloads stay in their own tables. This pass only examines SQL
    // structure and fixed witnesses. The provider owns semantic decoding.
    let invalid: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM retained_collections INDEXED BY active_collections_by_goal
                       WHERE removed=0 LIMIT 1 OFFSET 64)
         OR EXISTS(SELECT 1 FROM retained_collections INDEXED BY active_collections_by_goal
                   WHERE removed=0 GROUP BY goal HAVING count(*)>16)
         OR EXISTS(SELECT 1 FROM retained_outcomes
                   WHERE format<>1 OR typeof(outcome)<>'blob' OR length(outcome) NOT BETWEEN 1 AND 65536
                      OR typeof(digest)<>'blob' OR length(digest)<>32)
         OR EXISTS(SELECT 1 FROM retained_followup_outcomes
                   WHERE format<>2 OR typeof(outcome)<>'blob' OR length(outcome) NOT BETWEEN 1 AND 65536
                      OR typeof(digest)<>'blob' OR length(digest)<>32)
         OR EXISTS(
           SELECT 1 FROM collection_attempts l
           JOIN retained_collections c ON c.collection=l.collection
           JOIN attempts a ON a.consent=l.consent
           LEFT JOIN collection_attempts p ON p.collection=l.collection AND p.ordinal=l.ordinal-1
           LEFT JOIN attempts prior ON prior.consent=p.consent
           LEFT JOIN retained_followups f ON f.consent=l.consent
           LEFT JOIN retained_followups pf ON pf.consent=p.consent
           LEFT JOIN retained_outcomes o ON o.consent=l.consent
           LEFT JOIN retained_outcomes po ON po.consent=p.consent
           LEFT JOIN retained_followup_outcomes n ON n.consent=l.consent
           LEFT JOIN retained_followup_outcomes pn ON pn.consent=p.consent
           WHERE (l.ordinal>1 AND (p.consent IS NULL OR a.started<prior.started))
              OR (a.state='in_flight' AND EXISTS(
                   SELECT 1 FROM collection_attempts t WHERE t.collection=l.collection AND t.ordinal>l.ordinal))
              OR (c.removed=1 AND (f.consent IS NOT NULL OR o.consent IS NOT NULL OR n.consent IS NOT NULL))
              OR (c.removed=0 AND (
                   (l.ordinal=1 AND (f.consent IS NOT NULL OR n.consent IS NOT NULL))
                OR (l.ordinal>1 AND (f.consent IS NULL OR o.consent IS NOT NULL
                     OR f.predecessor IS NOT p.consent
                     OR coalesce(po.digest,pn.digest) IS NULL
                     OR f.predecessor_digest IS NOT coalesce(po.digest,pn.digest)
                     OR a.started<coalesce(po.observed,pn.observed)
                     OR (f.retry=0 AND (f.page<>2 OR coalesce(pf.page,1)<>1
                         OR a.operation=prior.operation OR prior.state<>'finished'))
                     OR (f.retry=1 AND (coalesce(pf.retry,0)<>0 OR prior.state<>'retryable'
                         OR prior.retry_at=9223372036854775807 OR a.started<prior.retry_at
                         OR f.page<>coalesce(pf.page,1) OR f.requested_offset<>coalesce(pf.requested_offset,0)
                         OR a.operation<>prior.operation))
                     OR EXISTS(SELECT 1 FROM attempts other LEFT JOIN collection_attempts ol ON ol.consent=other.consent
                               WHERE other.brief=a.brief AND other.operation=a.operation
                                 AND (ol.collection IS NULL OR ol.collection<>l.collection))))
                OR ((a.state='in_flight')<>(coalesce(o.observed,n.observed) IS NULL))
                OR coalesce(o.observed,n.observed)<a.started OR coalesce(o.observed,n.observed)>?1
                OR (a.state='retryable' AND a.retry_at<=coalesce(o.observed,n.observed)
                    AND a.retry_at<9223372036854775807))))",
        [last], |row| row.get(0),
    )?;
    require(!invalid)
}

pub(super) fn exact_first_membership(
    db: &Connection,
    first: &PantaFirstIdentity,
    removed: bool,
) -> Result<bool, PrivateStoreUnavailable> {
    Ok(db.query_row(
        "SELECT a.state='in_flight' FROM retained_collections c
         JOIN collection_attempts l ON l.collection=c.collection AND l.ordinal=1
         JOIN attempts a ON a.consent=l.consent
         WHERE c.collection=?1 AND c.goal=?2 AND c.brief=?3 AND c.provider='Panta'
           AND c.created=?4 AND c.removed=?5 AND a.consent=?6 AND a.brief=c.brief
           AND a.started=c.created AND a.admission_version=3 AND a.operation=?7 AND l.origin=?8",
        params![
            first.collection.to_string(),
            first.goal.to_string(),
            first.brief.to_string(),
            first.started,
            removed,
            first.consent.to_string(),
            &first.operation[..],
            &first.origin[..]
        ],
        |row| row.get(0),
    )?)
}

pub(super) fn exact_later_membership(
    db: &Connection,
    first: &PantaFirstIdentity,
    read: &PantaFollowupAttempt,
) -> Result<bool, PrivateStoreUnavailable> {
    Ok(db.query_row(
        "SELECT a.state='in_flight' FROM collection_attempts l JOIN attempts a ON a.consent=l.consent
         JOIN retained_followups f ON f.consent=l.consent
         WHERE l.collection=?1 AND a.brief=?2
           AND l.consent=?3 AND l.ordinal=?4 AND l.origin=?5 AND a.started=?6 AND a.operation=?7
           AND f.predecessor=?8 AND f.predecessor_digest=?9 AND f.page=?10
           AND f.requested_offset=?11 AND f.retry=?12",
        params![
            first.collection.to_string(),
            first.brief.to_string(),
            read.consent.to_string(),
            read.ordinal,
            &read.origin[..],
            read.started,
            &read.operation[..],
            read.predecessor.to_string(),
            &read.predecessor_digest[..],
            read.page,
            read.requested_offset,
            read.retry
        ],
        |row| row.get(0),
    )?)
}

pub(super) fn followup_change<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    change: impl FnOnce(&mut Connection, Clock) -> Result<Clock, PrivateStoreUnavailable>,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    if !reserved(&pair.main) {
        return PreparedPairResult::CheckOriginal;
    }
    let Ok(handle) = pair.journal.try_clone_to_owned() else {
        return PreparedPairResult::CheckOriginal;
    };
    let held = ExistingHistory {
        owner: guard,
        journal: handle.into(),
    };
    if !held.inactive() {
        return PreparedPairResult::CheckOriginal;
    }
    change_pair(pair, &held, |db| {
        require(held.inactive())?;
        let version = Layout::FollowupFixture.user_version();
        db.authorizer(Some(domain_read))?;
        let (previous, layout) = validated_layout(db, binding, version)?;
        require(layout == Layout::FollowupFixture)?;
        let expected = change(db, previous)?;
        db.authorizer(Some(domain_read))?;
        let (current, resulting_layout) = validated_layout(db, binding, version)?;
        require(resulting_layout == layout && current == expected)?;
        after(&indexed_rows(db))
    })
}

fn insert_followup(context: AuthContext<'_>) -> Authorization {
    if context.accessor.is_none()
        && context.database_name == Some("main")
        && matches!(
            context.action,
            AuthAction::Insert {
                table_name: "retained_followups" | "retained_followup_outcomes",
            }
        )
    {
        Authorization::Allow
    } else {
        modify(context)
    }
}

fn admit(
    db: &Connection,
    previous: &Clock,
    charge: &PantaFollowupCharge,
) -> Result<(), PrivateStoreUnavailable> {
    let PantaFollowupCharge {
        first,
        attempt: read,
    } = charge;
    require(
        !read.consent.is_nil()
            && (2..=4).contains(&read.ordinal)
            && read.started >= previous.last
            && read.started >= previous.hold
            && !exact_first_membership(db, first, false)?,
    )?;
    let allowed: bool = db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM attempts WHERE state='in_flight')
           AND (SELECT count(*) FROM attempts WHERE started>=?1)<6
           AND (SELECT count(*) FROM attempts WHERE brief=?2)<4
           AND (SELECT count(*) FROM attempts WHERE brief=?2 AND operation=?3)=?4
           AND (?4=1 OR (SELECT count(DISTINCT operation) FROM attempts WHERE brief=?2)<2)
           AND EXISTS(SELECT 1 FROM collection_attempts l
             JOIN attempts a ON a.consent=l.consent
             LEFT JOIN retained_outcomes o ON o.consent=l.consent
             LEFT JOIN retained_followup_outcomes n ON n.consent=l.consent
             LEFT JOIN retained_followups f ON f.consent=l.consent
             WHERE l.collection=?5 AND l.ordinal=?6-1 AND l.consent=?7
               AND NOT EXISTS(SELECT 1 FROM collection_attempts newer WHERE newer.collection=l.collection AND newer.ordinal>l.ordinal)
               AND coalesce(o.digest,n.digest)=?8 AND coalesce(o.observed,n.observed)<=?9
               AND ((?4=0 AND ?10=2 AND coalesce(f.page,1)=1 AND a.state='finished')
                 OR (?4=1 AND coalesce(f.retry,0)=0 AND a.state='retryable'
                      AND a.retry_at<9223372036854775807 AND a.retry_at<=?9 AND a.operation=?3
                      AND coalesce(f.page,1)=?10 AND coalesce(f.requested_offset,0)=?11)))",
        params![read.started.saturating_sub(60_000), first.brief.to_string(), &read.operation[..],
            read.retry, first.collection.to_string(), read.ordinal, read.predecessor.to_string(),
            &read.predecessor_digest[..], read.started, read.page, read.requested_offset],
        |row| row.get(0),
    )?;
    require(allowed)
}

pub(crate) fn charge_panta_followup_fixture<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    before: impl FnOnce(&PreparedRows<'_>) -> Result<PantaFollowupCharge, PrivateStoreUnavailable>,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    followup_change(
        pair,
        guard,
        binding,
        |db, previous| {
            let charge = before(&indexed_rows(db))?;
            admit(db, &previous, &charge)?;
            let PantaFollowupCharge {
                first,
                attempt: read,
            } = charge;
            let consent = read.consent.to_string();
            db.authorizer(Some(insert_followup))?;
            require(db.execute(
            "INSERT INTO attempts(consent,brief,operation,started,state,retry_at,admission_version)
                VALUES (?1,?2,?3,?4,'in_flight',0,3)",
            params![consent, first.brief.to_string(), &read.operation[..], read.started],
        )? == 1)?;
            require(db.execute(
            "INSERT INTO collection_attempts(collection,consent,ordinal,origin) VALUES (?1,?2,?3,?4)",
            params![first.collection.to_string(), consent, read.ordinal, &read.origin[..]],
        )? == 1)?;
            require(db.execute(
            "INSERT INTO retained_followups(consent,predecessor,predecessor_digest,page,requested_offset,retry)
                VALUES (?1,?2,?3,?4,?5,?6)",
            params![consent, read.predecessor.to_string(), &read.predecessor_digest[..],
                read.page, read.requested_offset, read.retry],
        )? == 1)?;
            require(
                db.execute(
                    "UPDATE provider SET last_clock=?1 WHERE singleton=1",
                    [read.started],
                )? == 1,
            )?;
            Ok(Clock {
                last: read.started,
                hold: previous.hold,
            })
        },
        after,
    )
}

pub(super) fn settlement_fields(
    observed: i64,
    accounting: PantaRemovedAccounting,
) -> Result<(&'static str, i64, i64), PrivateStoreUnavailable> {
    match accounting {
        PantaRemovedAccounting::Finished { hold_until: 0 } => Ok(("finished", 0, 0)),
        PantaRemovedAccounting::Retryable {
            retry_at,
            hold_until,
        } if (retry_at > observed || retry_at == i64::MAX)
            && (hold_until == 0 || hold_until == retry_at) =>
        {
            Ok(("retryable", retry_at, hold_until))
        }
        _ => Err(UNAVAILABLE),
    }
}

pub(crate) fn settle_panta_live_fixture<T>(
    pair: PreparedPair<'_>,
    guard: &impl PreparedPairCustody,
    binding: &[u8; 32],
    before: impl FnOnce(&PreparedRows<'_>) -> Result<PantaLiveSettlement, PrivateStoreUnavailable>,
    after: impl FnOnce(&PreparedRows<'_>) -> Result<T, PrivateStoreUnavailable>,
) -> PreparedPairResult<T> {
    followup_change(
        pair,
        guard,
        binding,
        |db, previous| {
            let settlement = before(&indexed_rows(db))?;
            let PantaLiveSettlement {
                first,
                attempt,
                observed,
                accounting,
                outcome,
                digest,
            } = settlement;
            require(observed >= previous.last && (1..=65_536).contains(&outcome.len()))?;
            let first_pending = exact_first_membership(db, &first, false)?;
            let (consent, statement) = match attempt {
            PantaLiveAttempt::First if first_pending && observed >= first.started =>
                (first.consent, INDEXED_INSERT_OUTCOME),
            PantaLiveAttempt::Followup(read)
                if !first_pending && observed >= read.started && exact_later_membership(db, &first, &read)? =>
                (read.consent, "INSERT INTO retained_followup_outcomes(consent,format,observed,outcome,digest)
                                VALUES (?1,2,?2,?3,?4)"),
            _ => return Err(UNAVAILABLE),
        };
            let (state, retry_at, hold_until) = settlement_fields(observed, accounting)?;
            db.authorizer(Some(insert_followup))?;
            let consent = consent.to_string();
            require(
                db.execute(
                    statement,
                    params![consent, observed, &outcome[..], &digest[..]],
                )? == 1,
            )?;
            require(db.execute(INDEXED_SETTLE_ATTEMPT, params![state, retry_at, consent])? == 1)?;
            require(db.execute(SETTLE_PROVIDER, params![observed, hold_until])? == 1)?;
            Ok(Clock {
                last: observed,
                hold: previous.hold.max(hold_until),
            })
        },
        after,
    )
}
