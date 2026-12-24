//! The enrolled, individual Campaign route. No renderer entry or real mail
//! implementation is accepted here. Only the disposable owner can start it.
use super::*;
use crate::{
    goal_agent::store::protected_application as database,
    saved_goal_entries::{
        ApplicationDecision, ApplicationPolicy, ApplicationStamp, HeldSavedGoal, ProposalEmployer,
        Unavailable,
    },
};
use ::uuid::Uuid;

#[cfg(test)]
pub(crate) use crate::goal_agent::types::{
    DeliveryStatus, SendInput, Session, UpdateAction, UpdateInput,
};

mod binding;
mod local_transport;

#[cfg(test)]
pub(crate) mod integrity;

/// A prepared, native, disposable account. Construction is separate from
/// holding a saved goal or reserving any application files.
pub(crate) struct LocalAccount(Account);

impl LocalAccount {
    #[cfg(test)]
    pub(crate) fn prepare() -> Result<Self> {
        let ready = Self(Account {
            id: "synthetic-account".into(),
            label: "Sender example".into(),
            generation: "original-generation".into(),
            sender_key: "synthetic-sender".into(),
        });
        ready.account(&ready.0.id, &ready.0.generation)?;
        Ok(ready)
    }

    fn validate(&self, review: &ApplicationReview) -> Result<Account> {
        if review.recipient != "hiring@example.invalid" || review.campaign_mail.is_none() {
            return Err(AgentError::new("application_email_unverified"));
        }
        bound_account(review, self)
    }
}

impl Mail for LocalAccount {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        if id != "synthetic-account"
            || generation != "original-generation"
            || id != self.0.id
            || generation != self.0.generation
            || self.0.label != "Sender example"
            || self.0.sender_key != "synthetic-sender"
        {
            return Err(AgentError::new("account_changed"));
        }
        Ok(Account {
            id: id.into(),
            generation: generation.into(),
            label: self.0.label.clone(),
            sender_key: self.0.sender_key.clone(),
        })
    }
    // The ordinary transport is never a fallback for a protected attempt.
    async fn send(&self, _: Envelope) -> MailResult {
        MailResult::Uncertain
    }
    async fn reconcile(&self, _: Lookup) -> MailResult {
        MailResult::Uncertain
    }
}

fn parse(id: &str) -> Result<Uuid> {
    uuid(id)?;
    Uuid::parse_str(id).map_err(|_| unavailable())
}

fn packet(app: &Application) -> Result<&CampaignMailPacket> {
    match &app
        .review
        .campaign_mail
        .as_ref()
        .ok_or_else(unavailable)?
        .packet
    {
        MailPacketBinding::Campaign(original) => Ok(original),
        MailPacketBinding::Panta(_) => Err(unavailable()),
    }
}

fn application<'a>(session: &'a Session, id: &str) -> Result<&'a Application> {
    session
        .applications
        .iter()
        .find(|app| app.id == id)
        .ok_or_else(unavailable)
}

fn held_error() -> AgentError {
    AgentError::new("employer_check_unavailable")
}

#[cfg(test)]
pub(crate) fn initialize(held: &HeldSavedGoal<'_>) -> Result<()> {
    held.with_campaign_employer(|_, _, current| {
        current()?;
        Ok(database::initialize(held.profile))
    })
    .map_err(|_| held_error())?
}

pub(crate) fn history(held: &HeldSavedGoal<'_>) -> Result<Session> {
    held.check_campaign_application()
        .map_err(|_| held_error())?;
    let result = database::read(held.profile, |db| {
        let session = store::load(db, &held.goal.id)?;
        binding::validate(db, held, &session)?;
        Ok(session)
    })?;
    held.check_campaign_application()
        .map_err(|_| held_error())?;
    Ok(result)
}

#[cfg(test)]
pub(crate) fn reservation_counts(held: &HeldSavedGoal<'_>) -> Result<[i64; 3]> {
    history(held)?;
    database::read(held.profile, |db| {
        db.query_row(
            "SELECT (SELECT count(*) FROM delivery_claims),
                    (SELECT count(*) FROM submission_sources),
                    (SELECT count(*) FROM application_uses)",
            [],
            |row| Ok([row.get(0)?, row.get(1)?, row.get(2)?]),
        )
        .map_err(Into::into)
    })
}

/// A synchronous loan from the current enrolled company reader and the
/// exact Campaign reservation. A lookup itself never admits a contact.
struct Protection<'a> {
    policy: &'a ApplicationPolicy<'a>,
    reviewed: &'a campaign::ReviewedApplication<'a>,
    packet: &'a CampaignMailPacket,
    current: &'a dyn Fn() -> std::result::Result<(), Unavailable>,
}

fn with_protection<T>(
    held: &HeldSavedGoal<'_>,
    packet: &CampaignMailPacket,
    operate: impl FnOnce(Protection<'_>) -> Result<T>,
) -> Result<T> {
    let goal = parse(&held.goal.id)?;
    held.with_campaign_employer(|employers, policy, current| {
        current()?;
        let answer = campaign::with_reviewed_application(
            held.profile,
            goal,
            packet.campaign_id,
            packet.assessment_id,
            employers,
            |reviewed| {
                operate(Protection {
                    policy,
                    reviewed,
                    packet,
                    current,
                })
            },
        )
        .map_err(|_| Unavailable)?;
        Ok(answer)
    })
    .map_err(|_| held_error())?
}

fn require_clear(decision: ApplicationDecision) -> Result<()> {
    match decision {
        ApplicationDecision::Clear => Ok(()),
        ApplicationDecision::Held => Err(held_error()),
        ApplicationDecision::Excluded => Err(AgentError::new("employer_excluded")),
        ApplicationDecision::FreshProposalRequired => Err(AgentError::new("new_review_required")),
    }
}

impl Protection<'_> {
    fn employer(&self, app: &Application) -> Result<ProposalEmployer> {
        if packet(app)? != self.packet {
            return Err(held_error());
        }
        (self.current)().map_err(|_| held_error())?;
        let verification = app
            .review
            .campaign_mail
            .as_ref()
            .ok_or_else(unavailable)?
            .verification_id;
        self.reviewed
            .employer(verification, campaign::now())
            .map_err(|_| held_error())
    }

    fn fresh(&self, app: &Application, authorization: Uuid) -> Result<ApplicationStamp> {
        self.policy
            .stamp(self.employer(app)?, parse(&app.id)?, authorization)
            .map_err(|_| held_error())
    }

    fn decision(
        &self,
        app: &Application,
        proof: &binding::Evidence,
    ) -> Result<ApplicationDecision> {
        let employer = self.employer(app)?;
        let id = parse(&app.id)?;
        let review = self
            .policy
            .check(employer, id, proof.review_id, Some(&proof.review));
        let decision = match (&app.mandate_id, &proof.approval) {
            (None, None) => review,
            (Some(mandate), Some(approval)) => {
                let actual = self
                    .policy
                    .check(employer, id, parse(mandate)?, Some(approval));
                match (review, actual) {
                    (ApplicationDecision::Held, _) | (_, ApplicationDecision::Held) => {
                        ApplicationDecision::Held
                    }
                    (ApplicationDecision::Clear, res) => res,
                    (res, _) => res,
                }
            }
            _ => return Err(held_error()),
        };
        (self.current)().map_err(|_| held_error())?;
        self.reviewed
            .confirm_current(employer, campaign::now())
            .map_err(|_| held_error())?;
        Ok(decision)
    }
}

pub(crate) fn update(
    held: &HeldSavedGoal<'_>,
    account: &LocalAccount,
    input: &UpdateInput,
) -> Result<Session> {
    if input.goal_id != held.goal.id {
        return Err(held_error());
    }
    let prior = history(held)?;
    let target = match &input.action {
        UpdateAction::ReviewApplication {
            campaign_packet: Some(binding),
            panta_packet: None,
            ..
        } => binding.as_ref(),
        UpdateAction::ApproveApplication { application_id, .. } => {
            packet(application(&prior, application_id)?)?
        }
        _ => return Err(unavailable()),
    };
    let hash = store::digest(&("protected-campaign-update-v1", input))?;
    let change = with_protection(held, target, |protection| {
        database::apply(
            held.profile,
            input.request(),
            hash,
            |db, state| binding::validate(db, held, state),
            |tx, session| {
                let id = match &input.action {
                    UpdateAction::ReviewApplication {
                        account_id,
                        account_generation,
                        recipient,
                        subject,
                        body,
                        ..
                    } => {
                        if recipient != "hiring@example.invalid" {
                            return Err(AgentError::new("application_email_unverified"));
                        }
                        super::review(
                            held.profile,
                            session,
                            account,
                            MailDraft {
                                account_id,
                                account_generation,
                                recipient,
                                subject,
                                body,
                                campaign_packet: Some(target),
                                panta_packet: None,
                            },
                        )?;
                        let app = session.applications.last().ok_or_else(unavailable)?;
                        let stamp = protection.fresh(app, parse(&input.request_id)?)?;
                        binding::record_review(tx, &held.goal.id, app, &input.request_id, &stamp)?;
                        let id = app.id.clone();
                        session.event(
                            "application_reviewed",
                            "The application is ready for an explicit mandate.",
                        )?;
                        id
                    }
                    UpdateAction::ApproveApplication {
                        application_id,
                        review_digest,
                    } => {
                        let app = application(session, application_id)?;
                        if app.status != DeliveryStatus::Review
                            || app.mandate_id.is_some()
                            || app.review_digest != *review_digest
                        {
                            return Err(AgentError::new("review_changed"));
                        }
                        let prior = binding::original(tx, held, app)?;
                        require_clear(protection.decision(app, &prior)?)?;
                        super::approve(
                            held.profile,
                            &held.goal.id,
                            session,
                            account,
                            application_id,
                            review_digest,
                        )?;
                        let app = application(session, application_id)?;
                        let mandate = parse(app.mandate_id.as_deref().ok_or_else(unavailable)?)?;
                        let stamp = protection.fresh(app, mandate)?;
                        binding::record_approval(
                            tx,
                            &held.goal.id,
                            app,
                            &input.request_id,
                            &prior,
                            &stamp,
                        )?;
                        session.event(
                            "application_approved",
                            "The person approved one exact application.",
                        )?;
                        application_id.clone()
                    }
                    _ => return Err(unavailable()),
                };
                let app = application(session, &id)?;
                let (_, materials) =
                    validate_review_with_account(held.profile, &held.goal.id, app, |review| {
                        account.validate(review)
                    })?;
                Ok((materials.claim, id))
            },
            |tx, state, id| {
                let app = application(state, id)?;
                let proof = binding::original(tx, held, app)?;
                account.validate(&app.review)?;
                require_clear(protection.decision(app, &proof)?)
            },
        )
    })?;
    Ok(change.session)
}

/// The envelope can leave this operation only after all three reservations
/// became durable. Replaying a request never produces a second envelope.
pub(crate) struct Claim {
    message: Envelope,
    original: Application,
    goal: String,
    reserved: crate::goal_agent::history::SubmissionIdentity,
}

pub(crate) fn claim(
    held: &HeldSavedGoal<'_>,
    account: &LocalAccount,
    input: &SendInput,
) -> Result<Claim> {
    if input.goal_id != held.goal.id {
        return Err(held_error());
    }
    let prior = history(held)?;
    let app = application(&prior, &input.application_id)?;
    let target = packet(app)?;
    if app.status != DeliveryStatus::Approved || app.mandate_id.as_ref() != Some(&input.mandate_id)
    {
        return Err(AgentError::new("mandate_unavailable"));
    }
    account.validate(&app.review)?;
    let hash = store::digest(&("protected-campaign-claim-v1", input))?;
    let mutation = with_protection(held, target, |protection| {
        database::apply(
            held.profile,
            input.request(),
            hash,
            |db, state| binding::validate(db, held, state),
            |tx, session| {
                let app = session.application(&input.application_id)?;
                let proof = binding::original(tx, held, app)?;
                require_clear(protection.decision(app, &proof)?)?;
                let (message, materials, reserved) = super::claim(
                    held.profile,
                    &held.goal.id,
                    tx,
                    app,
                    &input.mandate_id,
                    None,
                    |review| account.validate(review),
                )?;
                binding::record_claim(tx, &held.goal.id, app, &input.request_id, &proof)?;
                let original = app.clone();
                session.event(
                    "delivery_claimed",
                    "Kareero claimed the reviewed application for one submission.",
                )?;
                Ok((
                    materials,
                    Claim {
                        message,
                        original,
                        goal: held.goal.id.clone(),
                        reserved,
                    },
                ))
            },
            |tx, session, claim| {
                let app = application(session, &input.application_id)?;
                let proof = binding::original(tx, held, app)?;
                if !claim.reserved.matches_pending_mail(
                    tx,
                    &held.goal.id,
                    &claim.message.attempt_id,
                )? {
                    return Err(unavailable());
                }
                account.validate(&app.review)?;
                require_clear(protection.decision(app, &proof)?)
            },
        )
    })?;
    mutation
        .effect
        .ok_or_else(|| AgentError::new("mandate_unavailable"))
}

pub(crate) struct Ready {
    original: Application,
    goal: String,
    reserved: crate::goal_agent::history::SubmissionIdentity,
    transfer: local_transport::Transfer,
}

struct Attempt {
    goal: String,
    application: String,
    id: String,
}

pub(crate) struct Observer {
    attempt: Attempt,
    receiver: local_transport::Receiver,
    counts: local_transport::Counts,
}

pub(crate) struct Acceptance {
    attempt: Attempt,
    receipt: local_transport::Arrival,
}

impl Claim {
    /// Prepare a bounded local channel and independently verified message
    /// after releasing every claim guard. This operation cannot send.
    pub(crate) fn prepare(self) -> Result<(Ready, Observer)> {
        let attempt = Attempt {
            goal: self.goal.clone(),
            application: self.original.id.clone(),
            id: self.message.attempt_id.clone(),
        };
        let (transfer, receiver, counts) = local_transport::prepare(self.message, &self.original)?;
        Ok((
            Ready {
                original: self.original,
                goal: self.goal,
                reserved: self.reserved,
                transfer,
            },
            Observer {
                attempt,
                receiver,
                counts,
            },
        ))
    }
}

impl Observer {
    /// A disconnected receiver does not establish a prevention. Only the
    /// durable, guarded prevention record can do so.
    pub(crate) fn receive(self) -> Result<Option<Acceptance>> {
        let received = self.receiver.observe()?;
        Ok(received.map(|receipt| Acceptance {
            attempt: self.attempt,
            receipt,
        }))
    }
}

#[cfg(test)]
impl Observer {
    pub(crate) fn counts(&self) -> Observed {
        Observed(self.counts.clone())
    }
}

#[cfg(test)]
pub(crate) struct Observed(local_transport::Counts);

#[cfg(test)]
impl Observed {
    pub(crate) fn entries(&self) -> usize {
        self.0.entries()
    }
    pub(crate) fn arrivals(&self) -> usize {
        self.0.arrivals()
    }
}

struct EntryGuard<'a>(&'a mut ());

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum TransferOutcome {
    Entered,
    Prevented(binding::Prevention),
}

impl Ready {
    /// Reacquire the original account, destination, policy and actual claim.
    /// No callback, scheduler or future is between the final check and entry.
    pub(crate) fn enter(
        self,
        held: &HeldSavedGoal<'_>,
        account: &LocalAccount,
    ) -> Result<TransferOutcome> {
        if self.goal != held.goal.id {
            return Err(held_error());
        }
        let target = packet(&self.original)?;
        let attempt = self
            .original
            .attempt_id
            .as_deref()
            .ok_or_else(unavailable)?;
        with_protection(held, target, |protection| {
            database::write(held.profile, |tx, current| {
                let mut session = store::load(&tx, &held.goal.id)?;
                binding::validate(&tx, held, &session)?;
                let app = application(&session, &self.original.id)?;
                let proof = binding::original(&tx, held, app)?;
                if app.status != DeliveryStatus::Uncertain
                    || app.attempt_id != self.original.attempt_id
                    || app.mandate_id != self.original.mandate_id
                    || app.review_digest != self.original.review_digest
                    || proof.prevented.is_some()
                    || !self
                        .reserved
                        .matches_pending_mail(&tx, &held.goal.id, attempt)?
                {
                    return Err(unavailable());
                }
                let (_, materials) =
                    validate_review_with_account(held.profile, &held.goal.id, app, |review| {
                        account.validate(review)
                    })?;
                let identity = crate::goal_agent::history::SubmissionIdentity::for_original_source(
                    &materials.source,
                )?;
                if !identity.matches_pending_mail(&tx, &held.goal.id, attempt)? {
                    return Err(unavailable());
                }
                let mut outcome = None;
                materials.claim.commit(held.profile, || {
                    current()?;
                    let app = application(&session, &self.original.id)?;
                    account.validate(&app.review)?;
                    let decision = protection.decision(app, &proof)?;
                    current()?;
                    let reason = match decision {
                        ApplicationDecision::Held => return Err(held_error()),
                        ApplicationDecision::Clear => {
                            let mut active = ();
                            self.transfer.enter(EntryGuard(&mut active))?;
                            outcome = Some(TransferOutcome::Entered);
                            // The committed claim is still uncertain. A real
                            // receipt, obtained after release, can settle it.
                            tx.rollback()
                                .map_err(|_| AgentError::new("write_outcome_unknown"))?;
                            return Ok(());
                        }
                        ApplicationDecision::Excluded => binding::Prevention::Excluded,
                        ApplicationDecision::FreshProposalRequired => {
                            binding::Prevention::NewReviewRequired
                        }
                    };
                    drop(self.transfer);
                    binding::prevent(&tx, app, &proof, reason)?;
                    session.event(
                        "application_prevented",
                        "Kareero stopped this attempt before contacting the employer.",
                    )?;
                    binding::validate(&tx, held, &session)?;
                    current()?;
                    (protection.current)().map_err(|_| held_error())?;
                    database::commit_session(tx, &mut session)?;
                    outcome = Some(TransferOutcome::Prevented(reason));
                    Ok(())
                })?;
                outcome.ok_or_else(unavailable)
            })
        })
    }
}

/// A later exclusion cannot undo an already accepted message. A receipt
/// can settle only the one uncertain attempt that the receiver verified.
pub(crate) fn accept(held: &HeldSavedGoal<'_>, arrival: Acceptance) -> Result<Session> {
    let original = arrival.attempt;
    if original.goal != held.goal.id {
        return Err(unavailable());
    }
    held.check_campaign_application()
        .map_err(|_| held_error())?;
    database::checkpoint(
        held.profile,
        &original.goal,
        |db, session| {
            held.check_campaign_application()
                .map_err(|_| held_error())?;
            binding::validate(db, held, session)
        },
        |tx, session| {
            let app = session.application(&original.application)?;
            let proof = binding::original(tx, held, app)?;
            if app.status != DeliveryStatus::Uncertain
                || app.attempt_id.as_ref() != Some(&original.id)
                || proof.prevented.is_some()
                || app.receipt.is_some()
            {
                return Err(unavailable());
            }
            let reference = arrival.receipt.into_reference(&original.id)?;
            crate::goal_agent::history::settle_mail(tx, &original.id, true)?;
            app.status = DeliveryStatus::Sent;
            app.receipt = Some(DeliveryReceipt {
                attempt_id: original.id.clone(),
                provider_ref: reference,
                settled_at: now()?,
            });
            binding::record_acceptance(tx, app, &proof)?;
            session.event(
                "delivery_outcome",
                "The local receiver accepted the reviewed application.",
            )
        },
    )
}

pub(crate) use binding::Prevention;

pub(crate) fn prevention(
    held: &HeldSavedGoal<'_>,
    application_id: &str,
) -> Result<Option<(String, Prevention)>> {
    held.check_campaign_application()
        .map_err(|_| held_error())?;
    database::read(held.profile, |db| {
        let state = store::load(db, &held.goal.id)?;
        binding::validate(db, held, &state)?;
        let app = application(&state, application_id)?;
        let proof = binding::original(db, held, app)?;
        held.check_campaign_application()
            .map_err(|_| held_error())?;
        proof
            .prevented
            .map(|reason| Ok((app.attempt_id.clone().ok_or_else(unavailable)?, reason)))
            .transpose()
    })
}
