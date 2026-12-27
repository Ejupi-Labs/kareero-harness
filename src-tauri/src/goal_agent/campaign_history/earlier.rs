use super::*;
use sha2::{Digest, Sha256};
use std::fs::File;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct EarlierMailCandidate {
    pub(crate) campaign_id: Uuid,
    pub(crate) assessment_id: Uuid,
    attempt: String,
    pub(crate) settled_at: OffsetDateTime,
}

#[derive(PartialEq, Eq)]
pub(crate) struct EarlierMailPopulation {
    digest: [u8; 32],
    pub(crate) candidates: Vec<EarlierMailCandidate>,
}

fn earlier_time(
    receipt: &DeliveryReceipt,
    attempt: &str,
    cutoff: OffsetDateTime,
) -> Result<Option<OffsetDateTime>> {
    let settled = accepted_receipt_time(receipt, attempt)?;
    match settled.cmp(&cutoff) {
        std::cmp::Ordering::Less => Ok(Some(settled)),
        std::cmp::Ordering::Equal => Err(unavailable()),
        std::cmp::Ordering::Greater => Ok(None),
    }
}

fn population(
    db: &Connection,
    goal: &str,
    applications: &[Application],
    cutoff: OffsetDateTime,
) -> Result<EarlierMailPopulation> {
    let mut ids = HashSet::new();
    let mut attempts = std::collections::HashMap::new();
    let mut candidates = Vec::new();
    let mut accepted = Vec::new();
    for app in applications {
        uuid(&app.id)?;
        if !ids.insert(&app.id) {
            return Err(unavailable());
        }
        if let Some(attempt) = &app.attempt_id {
            uuid(attempt)?;
            if attempts.insert(attempt.as_str(), app.status).is_some() {
                return Err(unavailable());
            }
        }
        let packet = match app.review.campaign_mail.as_ref().map(|mail| &mail.packet) {
            Some(MailPacketBinding::Campaign(packet)) => packet,
            Some(MailPacketBinding::Panta(_)) => continue,
            // A submitted row without a typed original cannot establish a
            // complete Campaign census. This leaves its ordinary reader intact.
            None if app.receipt.is_some()
                || matches!(
                    app.status,
                    DeliveryStatus::Sent | DeliveryStatus::Sending | DeliveryStatus::Uncertain
                ) =>
            {
                return Err(unavailable());
            }
            None => continue,
        };
        match (app.status, &app.receipt) {
            (DeliveryStatus::Sent, Some(receipt)) => {
                let attempt = app.attempt_id.as_deref().ok_or_else(unavailable)?;
                if app.expiry_before_handoff.is_some()
                    || app.review_digest != review_digest(&app.review)?
                    || app.review.packet_operation_id
                        != packet.operation.packet_version_id.to_string()
                {
                    return Err(unavailable());
                }
                uuid(app.mandate_id.as_deref().ok_or_else(unavailable)?)?;
                accepted.push((attempt, delivery_key(&app.review)?));
                if let Some(settled_at) = earlier_time(receipt, attempt, cutoff)? {
                    candidates.push(EarlierMailCandidate {
                        campaign_id: packet.campaign_id,
                        assessment_id: packet.assessment_id,
                        attempt: attempt.into(),
                        settled_at,
                    });
                }
            }
            (
                DeliveryStatus::Review
                | DeliveryStatus::Approved
                | DeliveryStatus::Revoked
                | DeliveryStatus::NotSent,
                None,
            ) => {}
            _ => return Err(unavailable()),
        }
    }

    // Both independent indexes are bounded by the already verified attempt population.
    let mut statement = db.prepare(
        "SELECT CASE WHEN length(attempt_id)=36 THEN attempt_id END,
                CASE WHEN length(delivery_key)=64 THEN delivery_key END
         FROM delivery_claims WHERE goal_id=?1 ORDER BY attempt_id",
    )?;
    let mut rows = statement.query([goal])?;
    let mut claims = Vec::<(String, String)>::new();
    let mut claimed = HashSet::new();
    while let Some(row) = rows.next()? {
        let attempt: String = row.get(0)?;
        if !attempts.contains_key(attempt.as_str()) || !claimed.insert(attempt.clone()) {
            return Err(unavailable());
        }
        claims.push((attempt, row.get(1)?));
    }
    let mut statement = db.prepare(
        "SELECT CASE WHEN length(attempt)=36 THEN attempt END,
                CASE WHEN length(posting_key)=64 THEN posting_key END,
                CASE WHEN url_key IS NULL OR length(url_key)=64 THEN url_key ELSE '' END,
                settled FROM submission_sources WHERE goal=?1 AND channel='mail' ORDER BY attempt",
    )?;
    let mut rows = statement.query([goal])?;
    let mut submissions = Vec::<(String, String, Option<String>, bool)>::new();
    let mut reserved = HashSet::new();
    while let Some(row) = rows.next()? {
        let attempt: String = row.get(0)?;
        let status = attempts.get(attempt.as_str()).ok_or_else(unavailable)?;
        let settled: i64 = row.get(3)?;
        let url: Option<String> = row.get(2)?;
        if !reserved.insert(attempt.clone())
            || !matches!(settled, 0 | 1)
            || (settled == 1) != (*status == DeliveryStatus::Sent)
            || url.as_deref() == Some("")
        {
            return Err(unavailable());
        }
        submissions.push((attempt, row.get(1)?, url, settled == 1));
    }
    for (attempt, key) in accepted {
        if !claims
            .iter()
            .any(|(id, found)| id == attempt && found == &key)
            || !submissions
                .iter()
                .any(|(id, _, _, settled)| id == attempt && *settled)
        {
            return Err(unavailable());
        }
    }
    let bytes =
        serde_json::to_vec(&(applications, claims, submissions)).map_err(|_| unavailable())?;
    Ok(EarlierMailPopulation {
        digest: Sha256::digest(bytes).into(),
        candidates,
    })
}

pub(crate) fn earlier_mail_population(
    root: &Path,
    original: &File,
    goal: &str,
    cutoff: OffsetDateTime,
    current: impl Fn() -> bool,
) -> Result<EarlierMailPopulation> {
    Store::new(root).with_complete_mail_population(
        goal,
        Some(original),
        current,
        |db, apps, live| {
            let result = population(db, goal, &apps, cutoff)?;
            live()?;
            Ok(result)
        },
    )
}

pub(crate) struct EarlierMailRead<'a> {
    pub(crate) root: &'a Path,
    pub(crate) original: &'a File,
    pub(crate) cutoff: OffsetDateTime,
    pub(crate) population: &'a EarlierMailPopulation,
    pub(crate) candidate: &'a EarlierMailCandidate,
    pub(crate) opening: &'a crate::campaign::prior_application_history::OriginalEmployerOpening,
}

pub(crate) fn with_earlier_mail(
    read: EarlierMailRead<'_>,
    scope: OriginalCampaignMailScope<'_>,
    is_current: impl Fn() -> bool,
    with_packet: impl FnOnce(&Operation, ReadOriginalCampaignPacket<'_>) -> Result<()>,
    publish: impl FnOnce(&str, &dyn Fn() -> Result<()>) -> Result<()>,
) -> Result<()> {
    let goal = &scope.selection.goal_id;
    let posting = original_posting_key(&scope)?;
    Store::new(read.root).with_complete_mail_population(
        goal,
        Some(read.original),
        is_current,
        |db, apps, history_current| {
            if &population(db, goal, &apps, read.cutoff)? != read.population
                || !read.population.candidates.contains(read.candidate)
            {
                return Err(unavailable());
            }
            let app = apps
                .iter()
                .find(|app| app.attempt_id.as_deref() == Some(read.candidate.attempt.as_str()))
                .ok_or_else(unavailable)?;
            let evidence = app.review.campaign_mail.as_ref().ok_or_else(unavailable)?;
            if !owns_possible_attempt(app, &scope, &posting)?
                || !read.opening.matches_mail(
                    &evidence.evidence_digest,
                    &evidence.excerpt,
                    &app.review.recipient,
                )
            {
                return Err(unavailable());
            }
            history_current()?;
            with_packet(
                &campaign_packet(app)?.operation,
                Box::new(|packet, packet_current| {
                    let joined = || {
                        history_current()?;
                        packet_current()
                    };
                    joined()?;
                    match original_attempt(db, app, &scope, packet)? {
                        OriginalCampaignMail::Accepted { reference, preview }
                            if reference == read.candidate.attempt =>
                        {
                            publish(&preview, &joined)?;
                        }
                        _ => return Err(unavailable()),
                    }
                    joined()
                }),
            )?;
            history_current()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::goal_agent::types::{ApplicationReview, CampaignMailEvidence, CampaignMailPacket};

    fn recorded_mail() -> Application {
        let attempt = Uuid::new_v4().to_string();
        let operation = Operation {
            packet_version_id: Uuid::new_v4(),
            review_digest: "0".repeat(64),
        };
        let review = ApplicationReview {
            account_id: "synthetic-account".into(),
            account_label: "Synthetic account".into(),
            account_generation: "synthetic-generation".into(),
            sender_key: "synthetic-sender".into(),
            recipient: "recipient@example.invalid".into(),
            subject: "Application".into(),
            body: "Synthetic material".into(),
            vacancy_id: "synthetic-vacancy".into(),
            vacancy_title: "Synthetic role".into(),
            posting_identity: "1".repeat(64),
            packet_operation_id: operation.packet_version_id.to_string(),
            packet_version: 1,
            attachments: vec![],
            campaign_mail: Some(Box::new(CampaignMailEvidence {
                packet: MailPacketBinding::Campaign(CampaignMailPacket {
                    campaign_id: Uuid::new_v4(),
                    assessment_id: Uuid::new_v4(),
                    operation,
                }),
                verification_id: Uuid::new_v4(),
                source_url: "https://example.invalid/synthetic".into(),
                evidence_digest: "2".repeat(64),
                excerpt: "Synthetic application instructions".into(),
            })),
        };
        Application {
            id: Uuid::new_v4().to_string(),
            status: DeliveryStatus::Sent,
            review_digest: review_digest(&review).unwrap(),
            review,
            mandate_id: Some(Uuid::new_v4().to_string()),
            receipt: Some(DeliveryReceipt {
                attempt_id: attempt.clone(),
                provider_ref: "synthetic-accepted-mail".into(),
                settled_at: "2026-02-01T10:34:27Z".into(),
            }),
            followup: None,
            attempt_id: Some(attempt),
            approved_until: None,
            batch_id: None,
            expiry_before_handoff: None,
        }
    }

    fn history_indexes() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE delivery_claims (attempt_id TEXT PRIMARY KEY, delivery_key TEXT, goal_id TEXT) STRICT;
             CREATE TABLE submission_sources (
               attempt TEXT PRIMARY KEY, posting_key TEXT, url_key TEXT, settled INTEGER,
               goal TEXT, channel TEXT
             ) STRICT;",
        ).unwrap();
        db
    }

    fn record_claims(db: &Connection, goal: &str, app: &Application) {
        db.execute(
            "INSERT INTO delivery_claims VALUES (?1,?2,?3)",
            params![app.attempt_id, delivery_key(&app.review).unwrap(), goal],
        )
        .unwrap();
        db.execute(
            "INSERT INTO submission_sources VALUES (?1,?2,NULL,1,?3,'mail')",
            params![app.attempt_id, app.review.posting_identity, goal],
        )
        .unwrap();
    }

    #[test]
    fn complete_population_refuses_orphan_claims_and_changed_or_missing_settlement() {
        let app = recorded_mail();
        let original = app.receipt.as_ref().unwrap();
        let cutoff = accepted_receipt_time(original, &original.attempt_id).unwrap()
            + time::Duration::seconds(1);
        let db = history_indexes();
        let goal = Uuid::new_v4().to_string();
        let apps = [app];
        assert!(population(&db, &goal, &apps, cutoff).is_err());
        record_claims(&db, &goal, &apps[0]);
        let before = population(&db, &goal, &apps, cutoff).unwrap();
        assert_eq!(before.candidates.len(), 1);
        assert!(population(&db, &goal, &[], cutoff).is_err());
        db.execute("UPDATE submission_sources SET settled=0", [])
            .unwrap();
        assert!(population(&db, &goal, &apps, cutoff).is_err());
        db.execute(
            "UPDATE submission_sources SET settled=1, url_key=?1",
            ["3".repeat(64)],
        )
        .unwrap();
        let after = population(&db, &goal, &apps, cutoff).unwrap();
        assert!(before != after);
        db.execute("DELETE FROM delivery_claims", []).unwrap();
        assert!(population(&db, &goal, &apps, cutoff).is_err());
    }

    #[test]
    fn complete_population_keeps_all_earlier_attempts_and_refuses_uncertainty() {
        let first = recorded_mail();
        let second = recorded_mail();
        let mut later = recorded_mail();
        later.receipt.as_mut().unwrap().settled_at = "2026-02-01T10:34:29Z".into();
        let mut apps = [first, second, later];
        let cutoff = OffsetDateTime::parse("2026-02-01T10:34:28Z", &Rfc3339).unwrap();
        let db = history_indexes();
        let goal = Uuid::new_v4().to_string();
        for app in &apps {
            record_claims(&db, &goal, app);
        }
        let complete = population(&db, &goal, &apps, cutoff).unwrap();
        assert_eq!(complete.candidates.len(), 2);
        assert_eq!(
            complete.candidates[0].attempt,
            apps[0].attempt_id.as_deref().unwrap()
        );
        assert_eq!(
            complete.candidates[1].attempt,
            apps[1].attempt_id.as_deref().unwrap()
        );
        apps[2].status = DeliveryStatus::Uncertain;
        apps[2].receipt = None;
        assert!(population(&db, &goal, &apps, cutoff).is_err());
    }

    #[test]
    fn only_a_canonical_receipt_strictly_before_exclusion_is_a_candidate() {
        let attempt = Uuid::new_v4().to_string();
        let mut receipt = DeliveryReceipt {
            attempt_id: attempt.clone(),
            provider_ref: "synthetic-accepted-mail".into(),
            settled_at: "2026-02-01T10:34:27.431Z".into(),
        };
        let settled = accepted_receipt_time(&receipt, &attempt).unwrap();
        assert_eq!(
            earlier_time(&receipt, &attempt, settled + time::Duration::nanoseconds(1)).unwrap(),
            Some(settled)
        );
        assert!(earlier_time(&receipt, &attempt, settled).is_err());
        assert_eq!(
            earlier_time(&receipt, &attempt, settled - time::Duration::nanoseconds(1)).unwrap(),
            None
        );
        receipt.settled_at = "2026-02-01T11:34:27.431+01:00".into();
        assert!(earlier_time(&receipt, &attempt, settled).is_err());
    }
}
