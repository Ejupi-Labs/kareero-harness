use super::*;
use crate::goal_agent::{
    delivery::{Envelope, MailAttachment, MailResult},
    history::{self, SubmissionChannel},
};
use crate::{
    campaign::{self, matching},
    campaign_document_packet::{self, Member, Role},
    vacancy_assessment::EvidenceSource,
};

struct Ready {
    mandate: Mandate,
    cursor: i64,
    assessment_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attempt {
    attempt_id: String,
    assessment_id: Uuid,
    claimed_at: i64,
    status: String,
    selection: crate::vacancy_assessment::Selection,
    packet_digest: String,
    destination_digest: String,
    disclosure_digest: String,
    verification_id: Uuid,
    provider_reference: Option<String>,
}

pub(super) fn attempts(conn: &Connection, mandate: &str) -> Result<Vec<Attempt>> {
    let mut statement = conn.prepare(
        "SELECT record FROM gmail_mandate_attempts WHERE mandate=?1 ORDER BY rowid DESC LIMIT 20",
    )?;
    let rows = statement.query_map([mandate], |row| row.get::<_, String>(0))?;
    rows.map(|row| decode(&row?)).collect()
}

/// Created only after the pending outcome and shared submission identity commit.
pub(crate) struct Admission {
    outcome: Value,
    delivery: Option<(Attempt, Envelope)>,
}

pub(crate) type ClaimResult = std::result::Result<Admission, AgentError>;

struct Payload {
    source: EvidenceSource,
    selection: crate::vacancy_assessment::Selection,
    packet_digest: String,
    destination_digest: String,
    verification_id: Uuid,
    files: Vec<MailAttachment>,
}

fn due(mandate: &Mandate, at: i64) -> bool {
    mandate.state == State::Active
        && mandate.used < mandate.review.draft.max_attempts
        && mandate.next_at <= at
        && mandate.review.draft.expires_at > at
}

fn next_ready(root: &Path, at: i64) -> Result<Option<Ready>> {
    let due_grants: Vec<Mandate> = Store::new(root)
        .read_history(|conn| {
            if conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? == 2 {
                return Ok(Vec::new());
            }
            let mut query = conn.prepare(
                "SELECT id FROM gmail_mandates WHERE json_extract(record,'$.state')='active'
             AND json_extract(record,'$.nextAt')<=?1
             AND json_extract(record,'$.review.draft.expiresAt')>?1
             AND json_extract(record,'$.used')<json_extract(record,'$.review.draft.maxAttempts')
             ORDER BY COALESCE(json_extract(record,'$.lastCheck.pollOrder'),0),
                      json_extract(record,'$.nextAt'),rowid",
            )?;
            let rows = query.query_map([at], |row| row.get::<_, String>(0))?;
            rows.map(|row| load(conn, &row?)).collect()
        })?
        .unwrap_or_default();
    for mandate in due_grants {
        let class = &mandate.review.class;
        if gmail_candidates::current(root, class, at).is_err() {
            continue;
        }
        if let Some((cursor, assessment_id)) =
            gmail_candidates::next(root, class, mandate.cursor).map_err(|_| unavailable())?
        {
            return Ok(Some(Ready {
                mandate,
                cursor,
                assessment_id,
            }));
        }
    }
    Ok(None)
}

fn record_turn(tx: &Transaction<'_>, mandate: &mut Mandate, mut outcome: Value) -> Result<()> {
    let order: i64 = tx.query_row(
        "SELECT COALESCE(MAX(json_extract(record,'$.lastCheck.pollOrder')),0) FROM gmail_mandates",
        [],
        |row| row.get(0),
    )?;
    outcome["pollOrder"] = json!(order.checked_add(1).ok_or_else(unavailable)?);
    mandate.last_check = Some(outcome);
    save(tx, mandate)
}

impl Ready {
    fn report_blocked(&self, root: &Path, error: AgentError, at: i64) -> Result<Value> {
        let outcome =
            json!({"status":"held","assessmentId":self.assessment_id,"reason":error.code,"at":at});
        Store::new(root).write_history(|tx| {
            let mut active = load(tx, &self.mandate.id)?;
            if active == self.mandate && due(&active, at) {
                active.next_at = at + 60;
                record_turn(tx, &mut active, outcome.clone())?;
            }
            Ok(())
        })?;
        Ok(outcome)
    }

    fn check(&self, root: &Path, at: i64) -> Result<Payload> {
        let review = &self.mandate.review;
        let class = &review.class;
        let draft = &review.draft;
        gmail_candidates::current(root, class, at)
            .map_err(|_| AgentError::new("campaign_changed"))?;
        let (eligible, source) = gmail_candidates::check(
            root,
            class,
            self.assessment_id,
            review.instruction_policy(),
            self.mandate.authorized_at,
            at,
        )
        .map_err(|error| {
            if matches!(error, campaign::Error::StoreUnavailable) {
                unavailable()
            } else {
                AgentError::new("candidate_outside_class")
            }
        })?;
        let adopted = matching::adopt_for_packet(root, class.campaign_id, self.assessment_id)
            .map_err(|_| AgentError::new("stale_evidence"))?;
        if adopted.eligibility != eligible {
            return Err(AgentError::new("stale_evidence"));
        }
        let member = Member {
            role: Role::Cv,
            file_version_id: draft.document.file_version_id.clone(),
            filename: draft.document.filename.clone(),
            content_digest: draft.document.content_digest.clone(),
        };
        let (source_ref, packet_digest, mut files) = campaign_document_packet::bind_delegated(
            root,
            class.campaign_id,
            &eligible,
            &source,
            &adopted.selection,
            &member,
        )
        .map_err(|_| AgentError::new("stale_packet"))?;
        let file = files
            .pop()
            .filter(|file| file.bytes.len() == review.document_bytes)
            .ok_or_else(|| AgentError::new("stale_packet"))?;
        let content_type = draft.document.content_type()?;
        if !provider_connections::gmail::supports_attachments(
            draft.body.len(),
            std::iter::once((
                file.member.filename.as_str(),
                content_type,
                file.bytes.len(),
            )),
        ) {
            return Err(AgentError::new("unsupported_mail_attachments"));
        }
        Ok(Payload {
            source: source_ref,
            selection: adopted.selection,
            packet_digest,
            destination_digest: source.application_email_digest().ok_or_else(unavailable)?,
            verification_id: source.verification_id,
            files: vec![MailAttachment {
                name: file.member.filename,
                bytes: file.bytes,
                content_type,
            }],
        })
    }

    fn hold(
        &self,
        tx: &Transaction<'_>,
        mandate: &mut Mandate,
        reason: &str,
        at: i64,
    ) -> ClaimResult {
        let outcome =
            json!({"status":"held","assessmentId":self.assessment_id,"reason":reason,"at":at});
        mandate.cursor = self.cursor;
        record_turn(tx, mandate, outcome.clone())?;
        Ok(Admission {
            outcome,
            delivery: None,
        })
    }

    fn claim(
        &self,
        root: &Path,
        mail: &impl Mail,
        verified: Option<&Account>,
        clock: &impl Fn() -> i64,
    ) -> ClaimResult {
        campaign::with_application_claim(root, || {
            Store::new(root).write_history(|tx| {
                let mut active = load(tx, &self.mandate.id)?;
                let at = clock();
                if active != self.mandate || !due(&active, at) {
                    return Ok(Admission {
                        outcome: json!({"status":"mandate_changed"}),
                        delivery: None,
                    });
                }
                let payload = match self.check(root, at) {
                    Ok(payload) => payload,
                    Err(error)
                        if matches!(error.code, "candidate_outside_class" | "stale_evidence") =>
                    {
                        return self.hold(tx, &mut active, error.code, at);
                    }
                    Err(error) => return Err(error),
                };
                let account = bound_account(&active.review, mail)?;
                if !verified.is_some_and(|checked| {
                    checked.id == account.id
                        && checked.generation == account.generation
                        && checked.label == account.label
                        && checked.sender_key == account.sender_key
                }) {
                    return Err(AgentError::new("account_unavailable"));
                }
                let at = clock();
                if at >= active.review.draft.expires_at {
                    return Err(AgentError::new("mandate_expired"));
                }
                let draft = &active.review.draft;
                let attempt_id = new_id();
                let record = Attempt {
                    attempt_id: attempt_id.clone(),
                    assessment_id: self.assessment_id,
                    claimed_at: at,
                    status: "uncertain".into(),
                    selection: payload.selection,
                    packet_digest: payload.packet_digest,
                    destination_digest: payload.destination_digest,
                    verification_id: payload.verification_id,
                    disclosure_digest: digest(&(
                        &active.review_digest,
                        &draft.mailbox,
                        &draft.subject,
                        &draft.body,
                        &draft.document,
                    ))?,
                    provider_reference: None,
                };
                match history::claim_application(
                    root,
                    tx,
                    &payload.source,
                    &attempt_id,
                    SubmissionChannel::Mail,
                ) {
                    Ok(()) => (),
                    Err(error)
                        if matches!(
                            error.code,
                            "duplicate_application" | "application_history_requires_review"
                        ) =>
                    {
                        return self.hold(tx, &mut active, error.code, at);
                    }
                    Err(error) => return Err(error),
                }
                let envelope = Envelope {
                    account,
                    attempt_id: attempt_id.clone(),
                    message_id: delivery::message_id(&attempt_id),
                    recipient: draft.mailbox.clone(),
                    subject: draft.subject.clone(),
                    body: draft.body.clone(),
                    attachments: payload.files,
                    expires_at: Some(
                        OffsetDateTime::from_unix_timestamp(draft.expires_at)
                            .map_err(|_| unavailable())?,
                    ),
                };
                tx.execute(
                    "INSERT INTO gmail_mandate_attempts VALUES(?1,?2,?3,?4)",
                    params![
                        attempt_id,
                        active.id,
                        self.assessment_id.to_string(),
                        encode(&record)?
                    ],
                )?;
                active.used += 1;
                active.next_at = at + i64::from(draft.interval_minutes) * 60;
                active.cursor = self.cursor;
                record_turn(
                    tx,
                    &mut active,
                    json!({"status":"uncertain","assessmentId":self.assessment_id,"at":at}),
                )?;
                Ok(Admission {
                    outcome: json!({"status":"uncertain"}),
                    delivery: Some((record, envelope)),
                })
            })
        })
        .map_err(|_| AgentError::new("campaign_changed"))?
    }
}

fn settle(root: &Path, mut record: Attempt, reply: MailResult) -> Result<Value> {
    Store::new(root).write_history(|tx| {
        match reply {
            MailResult::Sent(reference) if text(&reference, 256, false, false).as_deref() == Ok(reference.as_str()) => {
                history::settle_mail(tx, &record.attempt_id, true)?;
                record.status = "connector_accepted".into();
                record.provider_reference = Some(reference);
            }
            MailResult::NotSent => {
                history::settle_mail(tx, &record.attempt_id, false)?;
                record.status = "not_sent".into();
            }
            _ => (),
        }
        if tx.execute(
            "UPDATE gmail_mandate_attempts SET record=?2 WHERE id=?1 AND json_extract(record,'$.status')='uncertain'",
            params![record.attempt_id, encode(&record)?],
        )? != 1
        {
            return Err(unavailable());
        }
        Ok(json!({"status":record.status,"attempt":record}))
    })
}

async fn run(
    root: &Path,
    ready: &Ready,
    mail: &impl Mail,
    clock: impl Fn() -> i64,
    gate: impl FnOnce(&mut dyn FnMut() -> ClaimResult) -> Option<ClaimResult>,
) -> Result<Value> {
    let review = &ready.mandate.review;
    // Avoid even probing the connector until current, retained data qualifies.
    let at = clock();
    let verified = if gmail_candidates::check(
        root,
        &review.class,
        ready.assessment_id,
        review.instruction_policy(),
        ready.mandate.authorized_at,
        at,
    )
    .is_ok()
    {
        let account = bound_account(review, mail)?;
        delivery::verify(mail, &account).await?;
        Some(account)
    } else {
        None
    };
    let mut claimed = false;
    let admission = gate(&mut || {
        if std::mem::replace(&mut claimed, true) {
            return Err(unavailable());
        }
        ready.claim(root, mail, verified.as_ref(), &clock)
    });
    let Some(admission) = admission else {
        return Ok(json!({"status":"idle"}));
    };
    let Admission { outcome, delivery } = admission?;
    if let Some((attempt, envelope)) = delivery {
        let reply = delivery::dispatch(mail, envelope).await;
        return settle(root, attempt, reply);
    }
    Ok(outcome)
}

/// The runner supplies its own device/campaign admission fence around the
/// synchronous claim callback. No provider future runs under that fence.
pub(crate) async fn poll_ready(
    root: &Path,
    gate: impl FnOnce(&mut dyn FnMut() -> ClaimResult) -> Option<ClaimResult>,
) -> Result<Value> {
    let Some(candidate) = next_ready(root, time_now())? else {
        return Ok(json!({"status":"idle"}));
    };
    let goal = candidate.mandate.review.class.goal_id.to_string();
    let result = run(
        root,
        &candidate,
        &Connections::new(root, &goal),
        time_now,
        gate,
    )
    .await;
    match result {
        Err(error)
            if matches!(
                error.code,
                "account_unavailable"
                    | "account_changed"
                    | "connection_unavailable"
                    | "connection_unsupported"
                    | "campaign_changed"
                    | "mandate_expired"
                    | "stale_packet"
                    | "unsupported_mail_attachments"
            ) =>
        {
            candidate.report_blocked(root, error, time_now())
        }
        other => other,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{career_documents, goal_agent::delivery::Lookup};
    use std::{future::Future, sync::Mutex};

    struct SyntheticMail {
        id: String,
        generation: String,
        messages: Mutex<Vec<Envelope>>,
    }

    impl Mail for SyntheticMail {
        fn account(&self, id: &str, generation: &str) -> Result<Account> {
            if id != self.id || generation != self.generation {
                return Err(AgentError::new("account_changed"));
            }
            Ok(Account {
                id: id.into(),
                generation: generation.into(),
                label: "Synthetic Gmail account".into(),
                sender_key: "synthetic-sender".into(),
            })
        }

        async fn send(&self, envelope: Envelope) -> MailResult {
            let mut messages = self.messages.lock().unwrap();
            messages.push(envelope);
            if messages.len() == 1 {
                MailResult::Uncertain
            } else {
                MailResult::Sent("synthetic-gmail-receipt".into())
            }
        }

        async fn reconcile(&self, _: Lookup) -> MailResult {
            MailResult::Uncertain
        }
    }

    pub(crate) async fn exercise_distinct_employers<F: Future<Output = Uuid>>(
        root: &Path,
        goal: Uuid,
        campaign: Uuid,
        at: i64,
        retain_candidates: impl FnOnce() -> F,
    ) {
        let mail = SyntheticMail {
            id: new_id(),
            generation: new_id(),
            messages: Mutex::default(),
        };
        let inspected = career_documents::inspect(
            "synthetic-cv.pdf",
            b"%PDF-1.7\nSynthetic bakery CV".to_vec(),
        )
        .unwrap();
        let original = DocumentStore::new(root)
            .import(
                &inspected,
                &inspected.metadata().token,
                &inspected.metadata().content_digest,
                "document",
                None,
                &new_id(),
            )
            .unwrap();
        let now = || at + 10;
        let invoke =
            |value: Value| execute(root, serde_json::from_value(value).unwrap(), &mail, at);
        let review = |board: &str, mailbox: &str, interval: u16, cap: u8, subject: &str| {
            invoke(json!({"version":1,"action":"review","goalId":goal,"requestId":new_id(),"draft":{
                "campaignId":campaign,"campaignRevision":1,"accountId":mail.id,"accountGeneration":mail.generation,
                "tenant":board,"mailbox":mailbox,"subject":subject,"body":"Please find my CV attached.",
                "document":{"fileVersionId":original.file_version_id,"filename":original.filename,
                            "contentDigest":original.content_digest},
                "intervalMinutes":interval,"maxAttempts":cap,"expiresAt":at+3500
            }})).unwrap()
        };
        let authorize = |review: &Value, id: &str| {
            invoke(
                json!({"version":1,"action":"authorize","goalId":goal,"requestId":id,
                "reviewId":review["review"]["id"],"reviewDigest":review["reviewDigest"]}),
            )
        };
        let control = |change: &str, id: &str, rev: u64| {
            invoke(
                json!({"version":1,"action":"control","goalId":goal,"requestId":new_id(),
                "mandateId":id,"expectedRevision":rev,"change":change}),
            )
            .unwrap()
        };
        let first = new_id();
        let second = new_id();
        let a = review(
            "first-bakery",
            "cv@first.example.invalid",
            30,
            2,
            "First bakery CV",
        );
        let b = review(
            "second-bakery",
            "hire@second.example.invalid",
            45,
            1,
            "Second bakery CV",
        );
        let original_grant = authorize(&a, &first).unwrap();
        assert_eq!(authorize(&a, &first).unwrap(), original_grant);
        assert_eq!(
            authorize(&a, &new_id()).unwrap_err().code,
            "mandate_already_configured"
        );
        authorize(&b, &second).unwrap();
        let overlapping = review(
            "first-bakery",
            "CV@first.example.invalid",
            60,
            3,
            "Changed template",
        );
        let reject_overlap = || {
            assert_eq!(
                authorize(&overlapping, &new_id()).unwrap_err().code,
                "mandate_already_configured"
            );
        };
        reject_overlap();
        control("pause", &first, 1);
        reject_overlap();
        control("resume", &first, 2);
        let new_employer = retain_candidates().await;
        for (mandate, expected) in [
            (&first, "held"),
            (&second, "held"),
            (&first, "uncertain"),
            (&second, "held"),
            (&second, "connector_accepted"),
        ] {
            let ready = next_ready(root, now()).unwrap().unwrap();
            assert_eq!(&ready.mandate.id, mandate);
            assert_eq!(
                run(root, &ready, &mail, now, |claim| Some(claim()))
                    .await
                    .unwrap()["status"],
                expected
            );
        }
        let grants = list(root, goal, now()).unwrap();
        for (id, delta, status) in [(&first, 1800, "active"), (&second, 2700, "cap_reached")] {
            let row = grants["mandates"]
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["id"] == *id)
                .unwrap();
            assert_eq!(row["used"], 1);
            assert_eq!(row["nextAt"], now() + delta);
            assert_eq!(row["status"], status);
        }
        assert!(next_ready(root, now()).unwrap().is_none());
        control("revoke", &first, 3);
        authorize(&overlapping, &new_id()).unwrap();

        // A new employer stays in the ordinary packet and individual Gmail-review path.
        let adopted = matching::adopt_for_packet(root, campaign, new_employer).unwrap();
        let reviews = campaign_document_packet::Reviews::default();
        let packet = reviews
            .review(
                root,
                campaign,
                new_employer,
                &adopted.selection,
                &[Member {
                    role: Role::Cv,
                    file_version_id: original.file_version_id,
                    filename: original.filename,
                    content_digest: original.content_digest,
                }],
            )
            .unwrap();
        let packet = reviews.save(root, &packet.operation).unwrap();
        let email = crate::goal_agent::types::CampaignMailPacket {
            campaign_id: campaign,
            assessment_id: new_employer,
            operation: packet.operation,
        };
        let mut session = crate::goal_agent::types::Session::empty(&goal.to_string());
        delivery::review(
            root,
            &mut session,
            &mail,
            delivery::MailDraft {
                account_id: &mail.id,
                account_generation: &mail.generation,
                recipient: "jobs@new.example.invalid",
                subject: "Individual bakery application",
                body: "Please review my CV.",
                campaign_packet: Some(&email),
            },
        )
        .unwrap();
        assert_eq!(
            session.applications[0].status,
            crate::goal_agent::types::DeliveryStatus::Review
        );
        let messages = mail.messages.lock().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].recipient, "cv@first.example.invalid");
        assert_eq!(messages[0].subject, "First bakery CV");
        assert_eq!(messages[1].recipient, "hire@second.example.invalid");
        assert_eq!(messages[1].subject, "Second bakery CV");
    }

    pub(crate) async fn exercise<F: Future<Output = ()>>(
        root: &Path,
        goal: Uuid,
        campaign: Uuid,
        at: i64,
        instruction: Option<&ObservedInstruction>,
        retain_candidates: impl FnOnce() -> F,
    ) {
        let mail = SyntheticMail {
            id: new_id(),
            generation: new_id(),
            messages: Mutex::default(),
        };
        let bytes = b"%PDF-1.7\nSynthetic bakery CV".to_vec();
        let inspected = career_documents::inspect("synthetic-cv.pdf", bytes.clone()).unwrap();
        let original = DocumentStore::new(root)
            .import(
                &inspected,
                &inspected.metadata().token,
                &inspected.metadata().content_digest,
                "document",
                None,
                &new_id(),
            )
            .unwrap();
        let invoke =
            |value: Value, when| execute(root, serde_json::from_value(value).unwrap(), &mail, when);
        assert!(next_ready(root, at).unwrap().is_none());
        let review_id = new_id();
        let mut input = json!({"version":1,"action":"review","goalId":goal,"requestId":review_id,"draft":{
            "campaignId":campaign,"campaignRevision":1,"accountId":mail.id,"accountGeneration":mail.generation,
            "tenant":"synthetic","mailbox":"applications@example.invalid","subject":"Bakery application",
            "body":"Please find my CV attached.","document":{"fileVersionId":original.file_version_id,
                "filename":original.filename,"contentDigest":original.content_digest},
            "intervalMinutes":15,"maxAttempts":2,"expiresAt":at+3500
        }});
        if let Some(selected) = instruction {
            let list = invoke(json!({"version":1,"action":"list","goalId":goal}), at).unwrap();
            assert!(
                list["instructions"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e == &json!(selected))
            );
            input["draft"]["instructionAssessmentId"] = json!(selected.assessment_id);
            let mut wrong = input.clone();
            wrong["requestId"] = json!(new_id());
            wrong["draft"]["mailbox"] = json!("other@example.invalid");
            assert_eq!(invoke(wrong, at).unwrap_err().code, "instruction_changed");
        }
        let review = invoke(input, at).unwrap();
        if let Some(selected) = instruction {
            assert_eq!(review["review"]["instruction"], json!(selected));
        }
        assert!(next_ready(root, at).unwrap().is_none());
        let id = new_id();
        let authorization = json!({"version":1,"action":"authorize","goalId":goal,"requestId":id,
            "reviewId":review_id,"reviewDigest":review["reviewDigest"]});
        let authorized = invoke(authorization.clone(), at).unwrap();
        assert_eq!(invoke(authorization, at).unwrap(), authorized);
        assert_eq!(mail.messages.lock().unwrap().len(), 0);
        retain_candidates().await;
        let clock = || at + 10;
        if instruction.is_some() {
            let previous = next_ready(root, clock()).unwrap().unwrap();
            assert_eq!(
                run(root, &previous, &mail, clock, |claim| Some(claim()))
                    .await
                    .unwrap()["reason"],
                "candidate_outside_class"
            );
        }
        let first = next_ready(root, clock()).unwrap().unwrap();
        let held = run(root, &first, &mail, clock, |claim| Some(claim()))
            .await
            .unwrap();
        assert_eq!(held["reason"], "candidate_outside_class");
        let second = next_ready(root, clock()).unwrap().unwrap();
        let control = |change, revision| {
            json!({"version":1,"action":"control","goalId":goal,"requestId":new_id(),
            "mandateId":id,"expectedRevision":revision,"change":change})
        };
        invoke(control("pause", 1), clock()).unwrap();
        let raced = run(root, &second, &mail, clock, |claim| Some(claim()))
            .await
            .unwrap();
        assert_eq!(raced["status"], "mandate_changed");
        assert!(next_ready(root, clock()).unwrap().is_none());
        invoke(control("resume", 2), clock()).unwrap();
        let second = next_ready(root, clock()).unwrap().unwrap();
        let changed_account = SyntheticMail {
            id: mail.id.clone(),
            generation: new_id(),
            messages: Mutex::default(),
        };
        assert_eq!(
            run(
                root,
                &second,
                &changed_account,
                clock,
                |claim| Some(claim())
            )
            .await
            .unwrap_err()
            .code,
            "account_changed"
        );
        let idle = run(root, &second, &mail, clock, |_| None).await.unwrap();
        assert_eq!(idle["status"], "idle");
        assert!(mail.messages.lock().unwrap().is_empty());
        let unknown = run(root, &second, &mail, clock, |claim| Some(claim()))
            .await
            .unwrap();
        assert_eq!(unknown["status"], "uncertain");
        assert!(next_ready(root, at + 900).unwrap().is_none());
        assert!(
            run(root, &second, &mail, clock, |claim| Some(claim()))
                .await
                .unwrap()["status"]
                == "mandate_changed"
        );
        assert_eq!(mail.messages.lock().unwrap().len(), 1);
        let third = next_ready(root, at + 910).unwrap().unwrap();
        let accepted = run(root, &third, &mail, || at + 910, |claim| Some(claim()))
            .await
            .unwrap();
        assert_eq!(accepted["status"], "connector_accepted");
        assert!(next_ready(root, at + 2000).unwrap().is_none());
        let capped = Store::new(root)
            .read_history(|conn| load(conn, &id))
            .unwrap()
            .unwrap();
        assert!(
            gmail_candidates::next(root, &capped.review.class, capped.cursor)
                .unwrap()
                .is_some()
        );
        {
            let sent = mail.messages.lock().unwrap();
            assert_eq!(sent.len(), 2);
            for envelope in &*sent {
                assert_eq!(envelope.subject, "Bakery application");
                assert_eq!(envelope.body, "Please find my CV attached.");
                assert_eq!(envelope.recipient, "applications@example.invalid");
                assert_eq!(envelope.attachments[0].bytes, bytes);
                assert_eq!(envelope.attachments.len(), 1);
            }
        }
        let recovered = list(root, goal, at + 2000).unwrap();
        assert_eq!(recovered["mandates"][0]["used"], 2);
        assert_eq!(recovered["mandates"][0]["status"], "cap_reached");
        let selection = serde_json::from_value::<crate::vacancy_assessment::Selection>(
            unknown["attempt"]["selection"].clone(),
        )
        .unwrap();
        let source = crate::assessment_store::choices(
            root,
            crate::vacancies::GetInput {
                goal_id: selection.goal_id,
                vacancy_id: selection.vacancy_id,
            },
        )
        .unwrap()
        .remove(0)
        .source;
        let mut other_goal = source;
        other_goal.goal_id = new_id();
        assert_eq!(
            history::claim_portal(root, &other_goal, &new_id())
                .unwrap_err()
                .code,
            "duplicate_application"
        );
        invoke(control("revoke", 3), at + 2001).unwrap();
        assert_eq!(
            list(root, goal, at + 2002).unwrap()["mandates"][0]["status"],
            "revoked"
        );
    }
}
