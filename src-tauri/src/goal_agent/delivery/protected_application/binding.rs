//! Check every private binding from the exact original request and session.
//! The response session contains no policy data or private employer notes.
use super::*;

pub(super) struct Evidence {
    pub(super) review_id: Uuid,
    pub(super) review: ApplicationStamp,
    pub(super) approval: Option<ApplicationStamp>,
    binding: [u8; 32],
    pub(super) prevented: Option<Prevention>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Prevention {
    Excluded,
    NewReviewRequired,
}

impl Prevention {
    fn key(self) -> &'static str {
        match self {
            Self::Excluded => "excluded",
            Self::NewReviewRequired => "new_review_required",
        }
    }
}

fn encode(stamp: &ApplicationStamp) -> Result<Vec<u8>> {
    let v = serde_json::to_vec(stamp).map_err(|_| unavailable())?;
    if v.is_empty() || v.len() > 2048 {
        return Err(unavailable());
    }
    Ok(v)
}

fn read_stamp(
    held: &HeldSavedGoal<'_>,
    app: &Application,
    authority: &str,
    bytes: &[u8],
) -> Result<ApplicationStamp> {
    let stamp: ApplicationStamp = serde_json::from_slice(bytes).map_err(|_| unavailable())?;
    if encode(&stamp)? != bytes
        || !stamp.belongs_to(
            held.applicant.applicant_id,
            held.applicant.enrollment_generation,
            parse(&held.goal.id)?,
            parse(&app.id)?,
            parse(authority)?,
        )
    {
        return Err(unavailable());
    }
    Ok(stamp)
}

fn operation(db: &Connection, goal: &str, request: &str) -> Result<[u8; 32]> {
    parse(request)?;
    let bytes: Vec<u8> = db.query_row(
        "SELECT digest FROM requests WHERE id=?1 AND goal_id=?2",
        [request, goal],
        |row| row.get(0),
    )?;
    bytes.try_into().map_err(|_| unavailable())
}

fn review_binding(
    db: &Connection,
    goal: &str,
    app: &Application,
    request: &str,
    bytes: &[u8],
) -> Result<[u8; 32]> {
    store::digest(&(
        "protected-campaign-review-v1",
        goal,
        &app.id,
        request,
        operation(db, goal, request)?,
        &app.review_digest,
        bytes,
    ))
}

fn approval_binding(
    db: &Connection,
    goal: &str,
    prior: [u8; 32],
    mandate: &str,
    request: &str,
    bytes: &[u8],
) -> Result<[u8; 32]> {
    store::digest(&(
        "protected-campaign-approval-v1",
        prior,
        mandate,
        request,
        operation(db, goal, request)?,
        bytes,
    ))
}

pub(super) fn record_review(
    tx: &Transaction<'_>,
    goal: &str,
    app: &Application,
    request: &str,
    stamp: &ApplicationStamp,
) -> Result<()> {
    let bytes = encode(stamp)?;
    let binding = review_binding(tx, goal, app, request, &bytes)?;
    tx.execute(
        "INSERT INTO application_reviews VALUES(?1,?2,?3,?4,?5,?6)",
        params![
            app.id,
            goal,
            request,
            app.review_digest,
            bytes,
            binding.as_slice()
        ],
    )?;
    Ok(())
}

pub(super) fn record_approval(
    tx: &Transaction<'_>,
    goal: &str,
    app: &Application,
    request: &str,
    prior: &Evidence,
    stamp: &ApplicationStamp,
) -> Result<()> {
    if prior.approval.is_some() || !stamp.follows_review(&prior.review) {
        return Err(unavailable());
    }
    let mandate = app.mandate_id.as_deref().ok_or_else(unavailable)?;
    let bytes = encode(stamp)?;
    let binding = approval_binding(tx, goal, prior.binding, mandate, request, &bytes)?;
    tx.execute(
        "INSERT INTO application_approvals VALUES(?1,?2,?3,?4,?5)",
        params![app.id, mandate, request, bytes, binding.as_slice()],
    )?;
    Ok(())
}

fn use_binding(
    db: &Connection,
    prior: [u8; 32],
    goal: &str,
    app: &Application,
    request: &str,
) -> Result<[u8; 32]> {
    let attempt = app.attempt_id.as_deref().ok_or_else(unavailable)?;
    parse(attempt)?;
    let key = delivery_key(&app.review)?;
    let (posting,url,settled):(String,Option<String>,bool)=db.query_row(
        "SELECT s.posting_key,s.url_key,s.settled FROM submission_sources s JOIN delivery_claims d ON d.attempt_id=s.attempt WHERE d.goal_id=?1 AND s.goal=?1 AND s.channel='mail' AND d.delivery_key=?2 AND s.attempt=?3",
        params![goal,key,attempt],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?;
    if posting != app.review.posting_identity || settled != (app.status == DeliveryStatus::Sent) {
        return Err(unavailable());
    }
    store::digest(&(
        "protected-campaign-use-v1",
        prior,
        attempt,
        request,
        operation(db, goal, request)?,
        key,
        posting,
        url,
    ))
}

pub(super) fn record_claim(
    tx: &Transaction<'_>,
    goal: &str,
    app: &Application,
    request: &str,
    prior: &Evidence,
) -> Result<()> {
    if prior.approval.is_none() || prior.prevented.is_some() {
        return Err(unavailable());
    }
    let binding = use_binding(tx, prior.binding, goal, app, request)?;
    tx.execute(
        "INSERT INTO application_uses VALUES(?1,?2,?3,?4)",
        params![app.attempt_id, app.mandate_id, request, binding.as_slice()],
    )?;
    Ok(())
}

// A settlement extends the original use, including both reservations.
// A substituted receipt in the public session must fail the next read.
fn accepted_binding(prior: [u8; 32], receipt: &DeliveryReceipt) -> Result<[u8; 32]> {
    store::digest(&("protected-campaign-acceptance-v1", prior, receipt))
}

pub(super) fn record_acceptance(
    tx: &Transaction<'_>,
    app: &Application,
    proof: &Evidence,
) -> Result<()> {
    let receipt = app.receipt.as_ref().ok_or_else(unavailable)?;
    if proof.approval.is_none()
        || proof.prevented.is_some()
        || app.status != DeliveryStatus::Sent
        || app.attempt_id.as_ref() != Some(&receipt.attempt_id)
    {
        return Err(unavailable());
    }
    let digest = accepted_binding(proof.binding, receipt)?;
    if tx.execute(
        "UPDATE application_uses SET binding=?1 WHERE attempt=?2 AND mandate=?3 AND binding=?4",
        params![
            digest.as_slice(),
            receipt.attempt_id,
            app.mandate_id,
            proof.binding.as_slice()
        ],
    )? != 1
    {
        return Err(unavailable());
    }
    Ok(())
}

fn prevention_binding(binding: [u8; 32], attempt: &str, reason: Prevention) -> Result<[u8; 32]> {
    store::digest(&(
        "protected-campaign-prevention-v1",
        binding,
        attempt,
        reason.key(),
    ))
}

pub(super) fn prevent(
    tx: &Transaction<'_>,
    app: &Application,
    evidence: &Evidence,
    reason: Prevention,
) -> Result<()> {
    let attempt = app.attempt_id.as_deref().ok_or_else(unavailable)?;
    if evidence.prevented.is_some()
        || app.status != DeliveryStatus::Uncertain
        || app.receipt.is_some()
    {
        return Err(unavailable());
    }
    let digest = prevention_binding(evidence.binding, attempt, reason)?;
    tx.execute(
        "INSERT INTO application_preventions VALUES(?1,?2,?3)",
        params![attempt, reason.key(), digest.as_slice()],
    )?;
    Ok(())
}

pub(super) fn original(
    db: &Connection,
    held: &HeldSavedGoal<'_>,
    app: &Application,
) -> Result<Evidence> {
    use rusqlite::OptionalExtension;
    let goal = held.goal.id.as_str();
    if review_digest(&app.review)? != app.review_digest
        || app.batch_id.is_some()
        || app.approved_until.is_some()
        || app.expiry_before_handoff.is_some()
        || app.followup.is_some()
        || app.review.attachments.len() != 2
    {
        return Err(unavailable());
    }
    packet(app)?;
    let (id,bytes,hash):(String,Vec<u8>,Vec<u8>)=db.query_row(
        "SELECT request,stamp,binding FROM application_reviews WHERE application=?1 AND goal=?2 AND review=?3",
        [&app.id,&held.goal.id,&app.review_digest],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?)))?;
    let binding = review_binding(db, goal, app, &id, &bytes)?;
    if hash != binding.as_slice() {
        return Err(unavailable());
    }
    let mut result = Evidence {
        review_id: parse(&id)?,
        review: read_stamp(held, app, &id, &bytes)?,
        approval: None,
        binding,
        prevented: None,
    };
    let approval = db
        .query_row(
            "SELECT mandate,request,stamp,binding FROM application_approvals WHERE application=?1",
            [&app.id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((mandate, request, bytes, hash)) = approval else {
        if app.status != DeliveryStatus::Review
            || app.mandate_id.is_some()
            || app.attempt_id.is_some()
            || app.receipt.is_some()
        {
            return Err(unavailable());
        }
        return Ok(result);
    };
    result.binding = approval_binding(db, goal, result.binding, &mandate, &request, &bytes)?;
    let stamp = read_stamp(held, app, &mandate, &bytes)?;
    if hash != result.binding.as_slice()
        || app.mandate_id.as_ref() != Some(&mandate)
        || !stamp.follows_review(&result.review)
    {
        return Err(unavailable());
    }
    result.approval = Some(stamp);
    let used = db
        .query_row(
            "SELECT attempt,request,binding FROM application_uses WHERE mandate=?1",
            [&mandate],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((attempt, request, hash)) = used else {
        if app.status != DeliveryStatus::Approved
            || app.attempt_id.is_some()
            || app.receipt.is_some()
        {
            return Err(unavailable());
        }
        return Ok(result);
    };
    if app.attempt_id.as_ref() != Some(&attempt) {
        return Err(unavailable());
    }
    result.binding = use_binding(db, result.binding, goal, app, &request)?;
    if let Some(receipt) = &app.receipt {
        result.binding = accepted_binding(result.binding, receipt)?;
    }
    if hash != result.binding.as_slice() {
        return Err(unavailable());
    }
    let stopped = db
        .query_row(
            "SELECT reason,binding FROM application_preventions WHERE attempt=?1",
            [&attempt],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?)),
        )
        .optional()?;
    if let Some((reason, hash)) = stopped {
        let reason = match reason.as_str() {
            "excluded" => Prevention::Excluded,
            "new_review_required" => Prevention::NewReviewRequired,
            _ => return Err(unavailable()),
        };
        if hash != prevention_binding(result.binding, &attempt, reason)?.as_slice() {
            return Err(unavailable());
        }
        result.prevented = Some(reason);
    }
    match (app.status, &app.receipt, result.prevented) {
        (DeliveryStatus::Uncertain, None, _) => {}
        (DeliveryStatus::Sent, Some(receipt), None)
            if receipt.attempt_id == attempt
                && !receipt.provider_ref.is_empty()
                && OffsetDateTime::parse(&receipt.settled_at, &Rfc3339).is_ok() => {}
        _ => return Err(unavailable()),
    }
    Ok(result)
}

pub(super) fn validate(db: &Connection, held: &HeldSavedGoal<'_>, session: &Session) -> Result<()> {
    if session.goal_id != held.goal.id
        || session.applications.len() > MAX_SESSION_APPLICATIONS
        || !session.batches.is_empty()
        || !session.companion_applications.is_empty()
        || !session.turns.is_empty()
    {
        return Err(unavailable());
    }
    let mut unique = HashSet::new();
    let mut claimed = 0usize;
    for app in &session.applications {
        if !unique.insert(&app.id) {
            return Err(unavailable());
        }
        original(db, held, app)?;
        claimed += usize::from(app.attempt_id.is_some());
    }
    for (sql, expected) in [
        (
            "SELECT count(*) FROM application_reviews WHERE goal=?1",
            unique.len(),
        ),
        (
            "SELECT count(*) FROM delivery_claims WHERE goal_id=?1",
            claimed,
        ),
        (
            "SELECT count(*) FROM submission_sources WHERE goal=?1",
            claimed,
        ),
    ] {
        let count: i64 = db.query_row(sql, [&session.goal_id], |row| row.get(0))?;
        if usize::try_from(count).ok() != Some(expected) {
            return Err(unavailable());
        }
    }
    Ok(())
}
