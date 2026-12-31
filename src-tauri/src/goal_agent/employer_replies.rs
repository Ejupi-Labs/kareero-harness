use super::{
    delivery, history, store,
    types::{
        AgentError, Application, ApplicationReview, DeliveryReceipt, DeliveryStatus, ReportedReply,
        Result, Session, UpdateAction, UpdateInput, now, text, unavailable, uuid,
    },
};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

pub(super) const SCHEMA: [(&str, &str); 1] = [(
    "employer_reply_reports",
    "CREATE TABLE employer_reply_reports (goal_id TEXT NOT NULL REFERENCES sessions(goal_id), request_id TEXT PRIMARY KEY NOT NULL REFERENCES requests(id) DEFERRABLE INITIALLY DEFERRED, revision INTEGER NOT NULL CHECK(revision > 0), record TEXT NOT NULL, digest BLOB NOT NULL CHECK(length(digest)=32), UNIQUE(goal_id,revision)) STRICT",
)];
const MAX_REPORTS: u32 = 512;
const MAX_RECORD_BYTES: i64 = 32 * 1024;
const MAX_WIRE_REVISION: u64 = 9_007_199_254_740_991;

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reservation {
    url_key: Option<String>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeliveryProof {
    account_id: String,
    account_generation: String,
    sender_key: String,
    delivery_key: String,
    posting_identity: String,
    reservation: Option<Reservation>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredReport {
    reply: ReportedReply,
    proof: DeliveryProof,
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn canonical_text(value: &str, max: usize, empty: bool, multiline: bool) -> bool {
    text(value, max, empty, multiline).is_ok_and(|normalized| normalized == value)
}

fn utc_timestamp(value: &str) -> bool {
    OffsetDateTime::parse(value, &Rfc3339).is_ok_and(|at| {
        at.offset() == UtcOffset::UTC
            && at
                .format(&Rfc3339)
                .is_ok_and(|canonical| canonical == value)
    })
}

fn calendar_day(value: &str) -> bool {
    let format = time::macros::format_description!("[year]-[month]-[day]");
    value.len() == 10
        && !value.starts_with("0000-")
        && time::Date::parse(value, &format).is_ok_and(|day| {
            day.format(&format)
                .is_ok_and(|canonical| canonical == value)
        })
}

/// A reply can have arrived from the day the application was sent through
/// today. The sender's time zone is not stored, so both ends allow every one:
/// a person entering their own local date is never refused.
fn received_day_possible(day: &str, settled_at: &str, now: OffsetDateTime) -> bool {
    let Ok(sent) = OffsetDateTime::parse(settled_at, &Rfc3339) else {
        return false;
    };
    let format = time::macros::format_description!("[year]-[month]-[day]");
    let (Ok(day), Some(earliest), Some(latest)) = (
        time::Date::parse(day, &format),
        sent.checked_sub(time::Duration::hours(12)),
        now.checked_add(time::Duration::hours(14)),
    ) else {
        return false;
    };
    (earliest.date()..=latest.date()).contains(&day)
}

fn validate_reply(reply: &ReportedReply) -> Result<()> {
    for id in [
        &reply.goal_id,
        &reply.request_id,
        &reply.application_id,
        &reply.attempt_id,
    ] {
        uuid(id)?;
    }
    if !valid_digest(&reply.review_digest)
        || !canonical_text(&reply.provider_ref, 256, false, false)
        || !utc_timestamp(&reply.settled_at)
        || !utc_timestamp(&reply.recorded_at)
        || !canonical_text(&reply.note, 2000, true, true)
        || reply
            .received_on
            .as_deref()
            .is_some_and(|day| !calendar_day(day))
        || !(2..=MAX_WIRE_REVISION).contains(&reply.revision)
    {
        return Err(AgentError::new("validation"));
    }
    Ok(())
}

fn original_request(reply: &ReportedReply) -> Result<UpdateInput> {
    Ok(UpdateInput {
        goal_id: reply.goal_id.clone(),
        request_id: reply.request_id.clone(),
        expected_revision: reply.revision.checked_sub(1).ok_or_else(unavailable)?,
        action: UpdateAction::RecordEmployerReply {
            application_id: reply.application_id.clone(),
            review_digest: reply.review_digest.clone(),
            attempt_id: reply.attempt_id.clone(),
            provider_ref: reply.provider_ref.clone(),
            settled_at: reply.settled_at.clone(),
            response: reply.response,
            received_on: reply.received_on.clone(),
            note: reply.note.clone(),
        },
    })
}

fn reply_request_digest(reply: &ReportedReply) -> Result<[u8; 32]> {
    store::digest(&("update", original_request(reply)?))
}

fn known_greenhouse_urls(review: &ApplicationReview) -> Result<[Option<String>; 2]> {
    let Some((tenant, posting)) = review.campaign_mail.as_ref().and_then(|evidence| {
        provider_connections::greenhouse::publication_identity(&evidence.source_url)
    }) else {
        return Ok([None, None]);
    };
    if history::posting_key(&format!("greenhouse:{tenant}"), &posting).as_deref()
        != Some(review.posting_identity.as_str())
    {
        return Err(unavailable());
    }
    let key = |host: &str| -> Result<Option<String>> {
        let url = reqwest::Url::parse(&format!("https://{host}/{tenant}/jobs/{posting}"))
            .map_err(|_| unavailable())?;
        Ok(Some(store::sha_hex(url.as_str().as_bytes())))
    };
    Ok([
        key("boards.greenhouse.io")?,
        key("job-boards.greenhouse.io")?,
    ])
}

fn reservation(
    db: &Connection,
    reply: &ReportedReply,
    review: &ApplicationReview,
) -> Result<Option<Reservation>> {
    let version = db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?;
    if version == 1 {
        return Ok(None);
    }
    let [url, alias] = known_greenhouse_urls(review)?;
    // Both the attempt and posting belong to the same original accepted mail.
    // A row under either conflicting key is not an absent legacy reservation.
    let mut statement = db.prepare(
        "SELECT CASE WHEN length(posting_key)=64 THEN posting_key END,
            CASE WHEN url_key IS NULL OR length(url_key)=64 THEN url_key ELSE '' END,
            CASE WHEN length(attempt)=36 THEN attempt END,CASE WHEN length(goal)=36 THEN goal END,
            CASE WHEN length(channel)<=6 THEN channel END,settled FROM submission_sources
         WHERE attempt=?1 OR posting_key=?2 OR url_key IN (?3,?4) LIMIT 2",
    )?;
    let mut rows = statement.query(params![
        reply.attempt_id,
        review.posting_identity,
        url,
        alias
    ])?;
    let Some(row) = rows.next()? else {
        // The older history format recorded the original durable delivery claim
        // before there was a separate posting reservation.
        return Ok(None);
    };
    let posting: String = row.get(0)?;
    let owned_url: Option<String> = row.get(1)?;
    let attempt: String = row.get(2)?;
    let goal: String = row.get(3)?;
    let channel: String = row.get(4)?;
    let settled: i64 = row.get(5)?;
    if posting != review.posting_identity
        || attempt != reply.attempt_id
        || goal != reply.goal_id
        || channel != "mail"
        || settled != 1
        || owned_url.as_deref().is_some_and(|key| !valid_digest(key))
        || (url.is_some() && owned_url != url && owned_url != alias)
        || rows.next()?.is_some()
    {
        return Err(unavailable());
    }
    Ok(Some(Reservation { url_key: owned_url }))
}

pub(super) fn verify_accepted_application(
    session: &Session,
    app: &Application,
    receipt: &DeliveryReceipt,
) -> Result<()> {
    if app.expiry_before_handoff.is_some()
        || app.mandate_id.as_deref().is_none_or(|id| uuid(id).is_err())
        || session
            .applications
            .iter()
            .filter(|other| {
                other.attempt_id.as_deref() == Some(receipt.attempt_id.as_str())
                    || other
                        .receipt
                        .as_ref()
                        .is_some_and(|original| original.attempt_id == receipt.attempt_id)
            })
            .count()
            != 1
    {
        return Err(unavailable());
    }
    let review = &app.review;
    if !valid_digest(&app.review_digest)
        || delivery::review_digest(review)? != app.review_digest
        || !valid_digest(&review.posting_identity)
        || !canonical_text(&review.account_id, 160, false, false)
        || !canonical_text(&review.account_label, 200, false, false)
        || !canonical_text(&review.account_generation, 240, false, false)
        || !canonical_text(&review.sender_key, 128, false, false)
        || delivery::address(&review.recipient).ok().as_deref() != Some(review.recipient.as_str())
    {
        return Err(unavailable());
    }
    Ok(())
}

fn original_proof(
    db: &Connection,
    session: &Session,
    reply: &ReportedReply,
) -> Result<DeliveryProof> {
    if reply.goal_id != session.goal_id {
        return Err(unavailable());
    }
    let mut matches = session
        .applications
        .iter()
        .filter(|app| app.id == reply.application_id);
    let app = matches
        .next()
        .ok_or_else(|| AgentError::new("application_not_found"))?;
    if matches.next().is_some() {
        return Err(unavailable());
    }
    if app.status != DeliveryStatus::Sent
        || app.attempt_id.as_deref() != Some(reply.attempt_id.as_str())
    {
        return Err(AgentError::new("delivery_unconfirmed"));
    }
    let receipt = app
        .receipt
        .as_ref()
        .filter(|receipt| {
            receipt.attempt_id == reply.attempt_id
                && receipt.provider_ref == reply.provider_ref
                && receipt.settled_at == reply.settled_at
        })
        .ok_or_else(|| AgentError::new("delivery_unconfirmed"))?;
    verify_accepted_application(session, app, receipt)?;
    let review = &app.review;
    if app.review_digest != reply.review_digest {
        return Err(AgentError::new("review_changed"));
    }
    let delivery_key = delivery::delivery_key(review)?;
    let claimed: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM delivery_claims WHERE delivery_key=?1 AND attempt_id=?2 AND goal_id=?3)",
        params![delivery_key, reply.attempt_id, reply.goal_id], |row| row.get(0),
    )?;
    if !claimed {
        return Err(unavailable());
    }
    Ok(DeliveryProof {
        account_id: review.account_id.clone(),
        account_generation: review.account_generation.clone(),
        sender_key: review.sender_key.clone(),
        delivery_key,
        posting_identity: review.posting_identity.clone(),
        reservation: reservation(db, reply, review)?,
    })
}

pub(super) fn record(
    tx: &Transaction<'_>,
    session: &mut Session,
    input: &UpdateInput,
) -> Result<()> {
    let UpdateAction::RecordEmployerReply {
        application_id,
        review_digest,
        attempt_id,
        provider_ref,
        settled_at,
        response,
        received_on,
        note,
    } = &input.action
    else {
        return Err(AgentError::new("validation"));
    };
    if session.reported_replies.is_none()
        || input.goal_id != session.goal_id
        || input.expected_revision.checked_add(1) != Some(session.revision)
    {
        return Err(unavailable());
    }
    if session.employer_reply_count >= MAX_REPORTS {
        return Err(AgentError::new("session_limit"));
    }
    let reply = ReportedReply {
        goal_id: input.goal_id.clone(),
        request_id: input.request_id.clone(),
        revision: session.revision,
        application_id: application_id.clone(),
        review_digest: review_digest.clone(),
        attempt_id: attempt_id.clone(),
        provider_ref: provider_ref.clone(),
        settled_at: settled_at.clone(),
        response: *response,
        received_on: received_on.clone(),
        note: note.clone(),
        recorded_at: now()?,
    };
    validate_reply(&reply)?;
    let proof = original_proof(tx, session, &reply)?;
    // Only a new report is held to these days. A saved one stays readable.
    if reply.received_on.as_deref().is_some_and(|day| {
        !received_day_possible(day, &reply.settled_at, OffsetDateTime::now_utc())
    }) {
        return Err(AgentError::new("validation"));
    }
    store::ensure_employer_replies(tx)?;
    let stored = StoredReport { reply, proof };
    let payload = serde_json::to_string(&stored).map_err(|_| unavailable())?;
    if payload.len() as i64 > MAX_RECORD_BYTES {
        return Err(unavailable());
    }
    let digest = store::digest(&("employer-reply-v1", &stored))?;
    tx.execute(
        "INSERT INTO employer_reply_reports VALUES (?1,?2,?3,?4,?5)",
        params![
            stored.reply.goal_id,
            stored.reply.request_id,
            i64::try_from(stored.reply.revision).map_err(|_| unavailable())?,
            payload,
            digest.as_slice(),
        ],
    )?;
    session.employer_reply_count += 1;
    Ok(())
}

pub(super) fn read(db: &Connection, session: &Session) -> Result<Vec<ReportedReply>> {
    let version = db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))?;
    if !(1..=5).contains(&version)
        || session.employer_reply_count > MAX_REPORTS
        || session.employer_reply_count as u64 > session.revision
    {
        return Err(unavailable());
    }
    if version < 4 {
        return if session.employer_reply_count == 0 {
            Ok(Vec::new())
        } else {
            Err(unavailable())
        };
    }
    let mut statement = db.prepare(
        "SELECT CASE WHEN length(goal_id)=36 THEN goal_id END,
            CASE WHEN length(request_id)=36 THEN request_id END,revision,
            CASE WHEN length(CAST(record AS BLOB))<=?2 THEN record END,
            CASE WHEN length(digest)=32 THEN digest END
         FROM employer_reply_reports WHERE goal_id=?1 ORDER BY revision LIMIT ?3",
    )?;
    let rows = statement.query_map(
        params![session.goal_id, MAX_RECORD_BYTES, MAX_REPORTS + 1],
        |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<Vec<u8>>>(4)?,
            ))
        },
    )?;
    let mut reports = Vec::new();
    let mut verified: HashMap<String, (ReportedReply, DeliveryProof)> = HashMap::new();
    let mut previous_revision = 0;
    for row in rows {
        let (goal, request, revision, payload, digest) = row?;
        let goal = goal.ok_or_else(unavailable)?;
        let request = request.ok_or_else(unavailable)?;
        let revision = u64::try_from(revision).map_err(|_| unavailable())?;
        if reports.len() >= session.employer_reply_count as usize
            || revision <= previous_revision
            || revision > session.revision
        {
            return Err(unavailable());
        }
        let payload = payload.ok_or_else(unavailable)?;
        let stored: StoredReport = serde_json::from_str(&payload).map_err(|_| unavailable())?;
        let expected = store::digest(&("employer-reply-v1", &stored))?;
        if digest.as_deref() != Some(expected.as_slice())
            || serde_json::to_string(&stored).map_err(|_| unavailable())? != payload
            || goal != session.goal_id
            || stored.reply.goal_id != goal
            || stored.reply.request_id != request
            || stored.reply.revision != revision
            || validate_reply(&stored.reply).is_err()
        {
            return Err(unavailable());
        }
        let prior: Option<(Option<String>, Option<Vec<u8>>)> = db.query_row(
            "SELECT CASE WHEN length(goal_id)=36 THEN goal_id END,CASE WHEN length(digest)=32 THEN digest END FROM requests WHERE id=?1",
            [&request], |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional()?;
        let expected_request = reply_request_digest(&stored.reply)?;
        if prior
            .as_ref()
            .and_then(|(owner, hash)| owner.as_deref().zip(hash.as_deref()))
            != Some((goal.as_str(), expected_request.as_slice()))
        {
            return Err(unavailable());
        }
        if let Some((earlier, proof)) = verified.get(&stored.reply.application_id) {
            // A second report on an application has independent words and time,
            // but must use the same exact immutable acceptance and proof.
            if earlier.review_digest != stored.reply.review_digest
                || earlier.attempt_id != stored.reply.attempt_id
                || earlier.provider_ref != stored.reply.provider_ref
                || earlier.settled_at != stored.reply.settled_at
                || *proof != stored.proof
            {
                return Err(unavailable());
            }
        } else {
            let proof = original_proof(db, session, &stored.reply).map_err(|_| unavailable())?;
            if proof != stored.proof {
                return Err(unavailable());
            }
            verified.insert(
                stored.reply.application_id.clone(),
                (stored.reply.clone(), proof),
            );
        }
        previous_revision = revision;
        reports.push(stored.reply);
    }
    if reports.len() != session.employer_reply_count as usize {
        return Err(unavailable());
    }
    Ok(reports)
}

#[cfg(target_os = "linux")]
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CampaignReply {
    revision: u64,
    response: super::types::EmployerResponse,
    received_on: Option<String>,
    note: String,
    recorded_at: String,
}

/// Select only after the complete ledger has been validated by its owner.
#[cfg(target_os = "linux")]
pub(super) fn select_campaign_replies(
    verified: Vec<ReportedReply>,
    goal: &str,
    application: &str,
    review_digest: &str,
    receipt: &DeliveryReceipt,
) -> Result<Vec<CampaignReply>> {
    if verified.len() > MAX_REPORTS as usize {
        return Err(unavailable());
    }
    let mut previous = 0;
    let mut replies = Vec::new();
    for reply in verified {
        if reply.goal_id != goal
            || !(2..=MAX_WIRE_REVISION).contains(&reply.revision)
            || reply.revision <= previous
        {
            return Err(unavailable());
        }
        previous = reply.revision;
        if reply.application_id != application {
            if reply.attempt_id == receipt.attempt_id {
                return Err(unavailable());
            }
            continue;
        }
        if reply.review_digest != review_digest
            || reply.attempt_id != receipt.attempt_id
            || reply.provider_ref != receipt.provider_ref
            || reply.settled_at != receipt.settled_at
        {
            return Err(unavailable());
        }
        replies.push(CampaignReply {
            revision: reply.revision,
            response: reply.response,
            received_on: reply.received_on,
            note: reply.note,
            recorded_at: reply.recorded_at,
        });
    }
    replies.reverse();
    Ok(replies)
}

pub(super) fn confirms_request(session: &Session, input: &UpdateInput) -> Result<()> {
    let reply = session
        .reported_replies
        .as_ref()
        .and_then(|rows| rows.iter().find(|row| row.request_id == input.request_id))
        .ok_or_else(unavailable)?;
    if reply_request_digest(reply)? != store::digest(&("update", input))? {
        return Err(unavailable());
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod campaign_read_tests;

#[cfg(test)]
mod received_day_tests {
    use super::*;

    fn at(value: &str) -> OffsetDateTime {
        OffsetDateTime::parse(value, &Rfc3339).unwrap()
    }

    #[test]
    fn a_reply_day_lies_between_the_send_and_today_in_every_time_zone() {
        let sent = "2026-03-10T11:00:00Z";
        let possible = |day, now| received_day_possible(day, sent, at(now));
        // West of UTC the send can still be on the previous day.
        assert!(possible("2026-03-09", "2026-03-10T12:00:00Z"));
        assert!(!possible("2026-03-08", "2026-03-10T12:00:00Z"));
        // Fourteen hours east of UTC, today begins at ten the previous morning.
        assert!(possible("2026-03-21", "2026-03-20T10:00:00Z"));
        assert!(!possible("2026-03-21", "2026-03-20T09:59:59Z"));
        assert!(possible("2026-03-20", "2026-03-20T00:00:00Z"));
        assert!(!possible("2026-03-22", "2026-03-20T23:59:59Z"));
        assert!(!received_day_possible(
            "2026-03-10",
            "not a time",
            at("2026-03-20T00:00:00Z")
        ));
    }
}
