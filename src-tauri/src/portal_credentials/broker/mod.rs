mod protocol;

pub use protocol::{
    CredentialFrame, Dispatch, FillOutcome, FillRefusal, FillResult, FormWitness, Preflight,
    Purpose, ReadyFrame, Session,
};

use super::{
    Vault, entry_secret,
    store::{Entry, Store},
    types::*,
};
use protocol::now_ms;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Intent {
    pub attempt_ref: String,
    pub authority_ref: String,
    pub revision: u32,
    pub purpose: Purpose,
    pub identity: Identity,
}

impl Intent {
    fn validate(&self, purpose: Purpose) -> Result<()> {
        id(&self.attempt_ref)?;
        id(&self.authority_ref)?;
        if self.purpose != purpose
            || self.revision == 0
            || self.identity.clone().canonical()? != self.identity
        {
            return Err(Failure::ScopeMismatch);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CredentialVersion {
    pub credential_ref: String,
    pub credential_revision: u32,
}

impl From<&Entry> for CredentialVersion {
    fn from(entry: &Entry) -> Self {
        Self {
            credential_ref: entry.id.clone(),
            credential_revision: entry.revision,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Operation {
    GenerateStageAndRetain,
    FillSignIn,
    FillRegistration,
    ActivateRegistration,
    ReconcileRegistration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Access {
    Person,
    Delegated,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PasswordRule {
    DefaultStrong,
}

pub struct Claim<'a> {
    pub intent: &'a Intent,
    pub authority_ref: &'a str,
    pub operation: Operation,
    pub credential: Option<&'a CredentialVersion>,
    pub session: Option<&'a Session>,
    pub dispatch: Option<&'a Dispatch>,
    pub password_rule: Option<PasswordRule>,
}

/// The runtime validates the exact native scope, spends the operation budget, and
/// holds its revocation fence through the callback. Bind fresh foreground approval
/// to the person-selected credential and dispatch for SignIn. Lock authority first.
pub trait Authority {
    fn with_claim<T>(&self, request: Claim<'_>, run: impl FnOnce(Access) -> Result<T>)
    -> Result<T>;
}

/// One verified, authenticated Companion attachment. Implementations recheck the
/// live attachment at delivery and finish within the supplied dispatch deadline.
/// Preflight has no effect. Fill may write only through the dedicated native frame.
pub trait Browser {
    fn preflight(&mut self, frame: &Preflight<'_>) -> Result<ReadyFrame>;
    fn fill(&mut self, frame: CredentialFrame<'_>) -> Result<FillResult>;
    fn activate_registration(
        &mut self,
        dispatch: &Dispatch,
        attempt_ref: &str,
    ) -> Result<Activation>;
}

pub enum Activation {
    Verified(RegistrationEvidence),
    Uncertain,
}

/// Construct only from positive receipt or account evidence verified by the
/// trusted native observer. A transport acknowledgment is insufficient.
pub struct RegistrationEvidence {
    pub attempt_ref: String,
    pub identity: Identity,
    pub evidence_ref: String,
}

impl RegistrationEvidence {
    fn matches(&self, intent: &Intent) -> bool {
        self.attempt_ref == intent.attempt_ref
            && self.identity == intent.identity
            && id(&self.evidence_ref).is_ok()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Proposed,
    FillClaimed,
    Filled,
    ActivationClaimed,
    Confirmed,
    NotDispatched,
    Uncertain,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Attempt {
    pub intent: Intent,
    pub credential: CredentialVersion,
    pub session: Session,
    pub phase: Phase,
    pub instance: Option<String>,
    pub fill: Option<Dispatch>,
    pub fill_outcome: Option<FillOutcome>,
    pub fill_reason: Option<FillRefusal>,
    pub evidence_ref: Option<String>,
}

impl Attempt {
    pub(super) fn validate(&self) -> Result<()> {
        self.intent.validate(self.intent.purpose)?;
        self.session.validate()?;
        id(&self.credential.credential_ref)?;
        if self.credential.credential_revision == 0 {
            return Err(Failure::Unavailable);
        }
        for reference in [&self.instance, &self.evidence_ref].into_iter().flatten() {
            id(reference)?;
        }
        Ok(())
    }

    pub(super) fn holds_registration(&self) -> bool {
        self.intent.purpose == Purpose::Registration && self.phase != Phase::NotDispatched
    }
}

pub(super) struct ClaimRecord<'a> {
    pub action_id: &'a str,
    pub ready_ref: Option<&'a str>,
    pub operation: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub attempt_ref: String,
    pub credential: CredentialVersion,
    pub phase: Phase,
    pub fill_outcome: Option<FillOutcome>,
    pub fill_reason: Option<FillRefusal>,
    pub evidence_ref: Option<String>,
}

pub struct Broker {
    vault: Vault,
    instance: String,
}

impl Broker {
    /// Keep a broker for the lifetime of the live native worker. A new broker
    /// conservatively treats outstanding registration effects as uncertain.
    pub fn new(profile: PathBuf) -> Result<Self> {
        Ok(Self {
            vault: Vault::new(profile)?,
            instance: fresh(),
        })
    }

    fn status_of(&self, attempt: &Attempt) -> Status {
        let phase = if (attempt.intent.purpose == Purpose::Registration
            && attempt.phase == Phase::Filled
            || matches!(attempt.phase, Phase::FillClaimed | Phase::ActivationClaimed))
            && attempt.instance.as_deref() != Some(self.instance.as_str())
        {
            Phase::Uncertain
        } else {
            attempt.phase
        };
        Status {
            attempt_ref: attempt.intent.attempt_ref.clone(),
            credential: attempt.credential.clone(),
            phase,
            fill_outcome: attempt.fill_outcome,
            fill_reason: attempt.fill_reason,
            evidence_ref: attempt.evidence_ref.clone(),
        }
    }

    pub fn status(&self, intent: &Intent) -> Result<Status> {
        intent.validate(intent.purpose)?;
        let store = Store::open(&self.vault.profile, false)?.ok_or(Failure::NotFound)?;
        let attempt = Self::find(&store, intent)?;
        Ok(self.status_of(&attempt))
    }

    fn find(store: &Store, intent: &Intent) -> Result<Attempt> {
        let attempt = store
            .attempt(&intent.attempt_ref)?
            .ok_or(Failure::NotFound)?;
        if attempt.intent != *intent {
            return Err(Failure::ScopeMismatch);
        }
        Ok(attempt)
    }

    fn selected(store: &Store, intent: &Intent, credential: &CredentialVersion) -> Result<Entry> {
        let row = Vault::select(
            store,
            &credential.credential_ref,
            credential.credential_revision,
        )?;
        if row.identity != intent.identity {
            return Err(Failure::ScopeMismatch);
        }
        if row.removed || !row.enabled {
            return Err(Failure::Disabled);
        }
        if row.pending_slot.is_some() || row.slot.is_none() {
            return Err(Failure::Uncertain);
        }
        Ok(row)
    }

    fn claim<'a>(
        intent: &'a Intent,
        operation: Operation,
        credential: Option<&'a CredentialVersion>,
        session: Option<&'a Session>,
        dispatch: Option<&'a Dispatch>,
    ) -> Claim<'a> {
        Claim {
            intent,
            authority_ref: &intent.authority_ref,
            operation,
            credential,
            session,
            dispatch,
            password_rule: None,
        }
    }

    /// The caller attests the reviewed form accepts the default 156-bit generator.
    /// A valid delegated claim must cover generation, staging and retention.
    pub fn stage_registration(
        &self,
        authority: &impl Authority,
        intent: &Intent,
        session: &Session,
        policy: Policy,
        password_rule: PasswordRule,
    ) -> Result<Status> {
        intent.validate(Purpose::Registration)?;
        session.validate()?;
        if [
            policy.generate_candidate,
            policy.stage_candidate,
            policy.retain_for_sign_in,
        ]
        .iter()
        .any(|mode| *mode != Decision::Delegable)
        {
            return Err(Failure::AuthorityRequired);
        }
        let claim = Claim {
            password_rule: Some(password_rule),
            ..Self::claim(
                intent,
                Operation::GenerateStageAndRetain,
                None,
                Some(session),
                None,
            )
        };
        authority.with_claim(claim, |access| {
            if access != Access::Delegated {
                return Err(Failure::AuthorityRequired);
            }
            let mut store = self.vault.writable()?;
            if let Some(mut attempt) = store.attempt(&intent.attempt_ref)? {
                if attempt.intent != *intent || attempt.phase != Phase::Proposed {
                    return Err(Failure::Conflict);
                }
                let mut row = Vault::select(
                    &store,
                    &attempt.credential.credential_ref,
                    attempt.credential.credential_revision,
                )?;
                if row.removed
                    || !row.enabled
                    || row.policy != policy
                    || row.attempt_ref.as_deref() != Some(intent.attempt_ref.as_str())
                {
                    return Err(Failure::ScopeMismatch);
                }
                if let Some(slot) = &row.pending_slot {
                    if entry_secret(&self.vault.keychain, slot)?.is_none() {
                        return Err(Failure::Uncertain);
                    }
                    self.vault.promote(&mut store, &mut row)?;
                }
                if row.slot.is_none() {
                    return Err(Failure::Uncertain);
                }
                if attempt.session != *session {
                    // There has been no disclosure. A newly authorized attachment can resume staging.
                    attempt.session = session.clone();
                    store.save_attempt(&attempt, None, None)?;
                }
                return Ok(self.status_of(&attempt));
            }
            if store.contains(&intent.identity)? || store.registration_held(&intent.identity)? {
                return Err(Failure::Conflict);
            }
            let password = generate()?;
            let slot = fresh();
            let mut row = Entry {
                id: fresh(),
                identity: intent.identity.clone(),
                revision: 1,
                enabled: true,
                policy,
                registration: RegistrationStatus::Proposed,
                attempt_ref: Some(intent.attempt_ref.clone()),
                slot: None,
                pending_slot: Some(slot.clone()),
                retired_slot: None,
                removed: false,
            };
            let attempt = Attempt {
                intent: intent.clone(),
                credential: (&row).into(),
                session: session.clone(),
                phase: Phase::Proposed,
                instance: None,
                fill: None,
                fill_outcome: None,
                fill_reason: None,
                evidence_ref: None,
            };
            store.save_attempt(&attempt, Some(&row), None)?;
            self.vault
                .write_reserved(&mut store, &mut row, &slot, &password)?;
            Ok(self.status_of(&attempt))
        })
    }

    pub fn fill(
        &self,
        authority: &impl Authority,
        browser: &mut impl Browser,
        intent: &Intent,
        credential: &CredentialVersion,
        dispatch: &Dispatch,
    ) -> Result<Status> {
        intent.validate(intent.purpose)?;
        dispatch.validate(&intent.identity, intent.purpose, now_ms())?;
        let operation = match intent.purpose {
            Purpose::SignIn => Operation::FillSignIn,
            Purpose::Registration => Operation::FillRegistration,
        };
        authority.with_claim(
            Self::claim(
                intent,
                operation,
                Some(credential),
                Some(&dispatch.form.session),
                Some(dispatch),
            ),
            |access| {
                let mut store = self.vault.writable()?;
                let mut row = Self::selected(&store, intent, credential)?;
                let mut attempt = match intent.purpose {
                    Purpose::SignIn if access == Access::Person => {
                        if row.registration != RegistrationStatus::None
                            && row.registration != RegistrationStatus::Confirmed
                        {
                            return Err(Failure::AuthorityRequired);
                        }
                        if store.attempt(&intent.attempt_ref)?.is_some()
                            || store.sign_in_authority_used(&intent.authority_ref)?
                        {
                            return Err(Failure::Conflict);
                        }
                        Attempt {
                            intent: intent.clone(),
                            credential: credential.clone(),
                            session: dispatch.form.session.clone(),
                            phase: Phase::Proposed,
                            instance: None,
                            fill: None,
                            fill_outcome: None,
                            fill_reason: None,
                            evidence_ref: None,
                        }
                    }
                    Purpose::Registration
                        if access == Access::Delegated
                            && row.policy.fill_registration_password == Decision::Delegable =>
                    {
                        let staged = Self::find(&store, intent)?;
                        if staged.credential != *credential
                            || staged.session != dispatch.form.session
                            || row.attempt_ref.as_deref() != Some(intent.attempt_ref.as_str())
                        {
                            return Err(Failure::ScopeMismatch);
                        }
                        if staged.phase != Phase::Proposed
                            || row.registration != RegistrationStatus::Proposed
                        {
                            return Err(Failure::Conflict);
                        }
                        staged
                    }
                    _ => return Err(Failure::AuthorityRequired),
                };
                let ready = browser.preflight(&Preflight::new(dispatch, &intent.attempt_ref))?;
                let ready_ref = ready.checked_ref(dispatch)?;
                if !dispatch.live(now_ms()) {
                    return Err(Failure::AuthorityExpired);
                }
                attempt.phase = Phase::FillClaimed;
                attempt.instance = Some(self.instance.clone());
                attempt.fill = Some(dispatch.clone());
                if intent.purpose == Purpose::Registration {
                    row.registration = RegistrationStatus::Pending;
                }
                store.save_attempt(
                    &attempt,
                    Some(&row),
                    Some(ClaimRecord {
                        action_id: &dispatch.action_id,
                        ready_ref: Some(ready_ref),
                        operation: "fill",
                    }),
                )?;

                let bytes = row
                    .slot
                    .as_deref()
                    .map(|slot| entry_secret(&self.vault.keychain, slot))
                    .transpose();
                let (outcome, reason) = match bytes {
                    Ok(Some(Some(bytes))) if dispatch.live(now_ms()) => browser
                        .fill(CredentialFrame::new(dispatch, ready_ref, &bytes))
                        .and_then(|result| result.checked_outcome(dispatch))
                        .unwrap_or((FillOutcome::Uncertain, None)),
                    _ => (FillOutcome::NoEffect, None),
                };
                attempt.fill_outcome = Some(outcome);
                attempt.fill_reason = reason;
                attempt.phase = match outcome {
                    FillOutcome::Filled => Phase::Filled,
                    FillOutcome::NoEffect | FillOutcome::AwaitingPerson => Phase::NotDispatched,
                    FillOutcome::Uncertain => Phase::Uncertain,
                };
                if intent.purpose == Purpose::Registration {
                    row.registration = match attempt.phase {
                        Phase::NotDispatched => RegistrationStatus::Proposed,
                        Phase::Uncertain => RegistrationStatus::Uncertain,
                        _ => RegistrationStatus::Pending,
                    };
                }
                store
                    .save_attempt(&attempt, Some(&row), None)
                    .map_err(|_| Failure::Uncertain)?;
                Ok(self.status_of(&attempt))
            },
        )
    }

    pub fn activate_registration(
        &self,
        authority: &impl Authority,
        browser: &mut impl Browser,
        intent: &Intent,
        credential: &CredentialVersion,
        dispatch: &Dispatch,
    ) -> Result<Status> {
        intent.validate(Purpose::Registration)?;
        dispatch.validate(&intent.identity, Purpose::Registration, now_ms())?;
        authority.with_claim(
            Self::claim(
                intent,
                Operation::ActivateRegistration,
                Some(credential),
                Some(&dispatch.form.session),
                Some(dispatch),
            ),
            |access| {
                let mut store = self.vault.writable()?;
                let row = Self::selected(&store, intent, credential)?;
                if access != Access::Delegated
                    || row.policy.activate_registration != Decision::Delegable
                {
                    return Err(Failure::AuthorityRequired);
                }
                let mut attempt = Self::find(&store, intent)?;
                if attempt.credential != *credential || attempt.session != dispatch.form.session {
                    return Err(Failure::ScopeMismatch);
                }
                let fill = attempt.fill.as_ref().ok_or(Failure::Conflict)?;
                if !fill.form.same_form(&dispatch.form)
                    || fill.form.witness_ref == dispatch.form.witness_ref
                    || dispatch.seq <= fill.seq + 1
                {
                    return Err(Failure::StalePage);
                }
                if attempt.phase != Phase::Filled
                    || attempt.instance.as_deref() != Some(self.instance.as_str())
                    || row.registration != RegistrationStatus::Pending
                {
                    return Err(Failure::Uncertain);
                }
                if !dispatch.live(now_ms()) {
                    return Err(Failure::AuthorityExpired);
                }
                attempt.phase = Phase::ActivationClaimed;
                store.save_attempt(
                    &attempt,
                    None,
                    Some(ClaimRecord {
                        action_id: &dispatch.action_id,
                        ready_ref: None,
                        operation: "activate",
                    }),
                )?;
                match browser.activate_registration(dispatch, &intent.attempt_ref) {
                    Ok(Activation::Verified(evidence)) if evidence.matches(intent) => {
                        Self::settle(&mut store, &mut attempt, evidence)?;
                    }
                    _ => {
                        let mut row = row;
                        row.registration = RegistrationStatus::Uncertain;
                        attempt.phase = Phase::Uncertain;
                        store
                            .save_attempt(&attempt, Some(&row), None)
                            .map_err(|_| Failure::Uncertain)?;
                    }
                }
                Ok(self.status_of(&attempt))
            },
        )
    }

    pub fn reconcile_registration(
        &self,
        authority: &impl Authority,
        intent: &Intent,
        authority_ref: &str,
        evidence: RegistrationEvidence,
    ) -> Result<Status> {
        intent.validate(Purpose::Registration)?;
        id(authority_ref)?;
        if !evidence.matches(intent) {
            return Err(Failure::ScopeMismatch);
        }
        authority.with_claim(
            Claim {
                intent,
                authority_ref,
                operation: Operation::ReconcileRegistration,
                credential: None,
                session: None,
                dispatch: None,
                password_rule: None,
            },
            |access| {
                let mut store = self.vault.writable()?;
                let mut attempt = Self::find(&store, intent)?;
                if attempt.phase == Phase::Confirmed {
                    if attempt.evidence_ref.as_deref() == Some(evidence.evidence_ref.as_str()) {
                        return Ok(self.status_of(&attempt));
                    }
                    return Err(Failure::Conflict);
                }
                if !matches!(
                    attempt.phase,
                    Phase::FillClaimed
                        | Phase::Filled
                        | Phase::ActivationClaimed
                        | Phase::Uncertain
                ) {
                    return Err(Failure::Conflict);
                }
                if access == Access::Delegated {
                    let row = store
                        .by_id(&attempt.credential.credential_ref)?
                        .ok_or(Failure::AuthorityRequired)?;
                    if row.policy.reconcile_registration != Decision::Delegable {
                        return Err(Failure::AuthorityRequired);
                    }
                }
                Self::settle(&mut store, &mut attempt, evidence)?;
                Ok(self.status_of(&attempt))
            },
        )
    }

    fn settle(
        store: &mut Store,
        attempt: &mut Attempt,
        evidence: RegistrationEvidence,
    ) -> Result<()> {
        let mut row = store.by_id(&attempt.credential.credential_ref)?;
        if let Some(row) = &mut row {
            if row.identity != attempt.intent.identity
                || row.attempt_ref.as_deref() != Some(attempt.intent.attempt_ref.as_str())
            {
                return Err(Failure::Uncertain);
            }
            row.registration = RegistrationStatus::Confirmed;
        }
        attempt.phase = Phase::Confirmed;
        attempt.evidence_ref = Some(evidence.evidence_ref);
        store
            .save_attempt(attempt, row.as_ref(), None)
            .map_err(|_| Failure::Uncertain)
    }
}

#[cfg(test)]
mod tests;
