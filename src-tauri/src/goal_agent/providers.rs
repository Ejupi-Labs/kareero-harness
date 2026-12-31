use super::{
    LocalModelAdapter,
    delivery::{Account, Envelope, Lookup, Mail, MailResult},
    store::sha_hex,
    turns::{Model, ModelFailure, ModelReply, ModelRequest},
    types::{AgentError, Result, uuid},
};
use crate::mail_request_observer::Operation;
use crate::model_transport::AGENT_FINAL_QUESTION;
use crate::provider_connection_commands::CATALOG;
use provider_connections::{
    Failure,
    config::{CatalogState, ProviderConnection, ProviderStore},
    generation::{self, ModelTurn},
    gmail::{self, ClaimedEmail, DeliveryOutcome, GmailAccount},
    vault::SystemVault,
};
use serde::Serialize;
use std::path::Path;
use uuid::Uuid;

#[cfg(target_os = "linux")]
use super::delivery::{
    ExpiringAccountVerification, NativeMailAdmission, OriginalMailAuthority,
    VerifiedNativeMailAccount,
};
use provider_connections::gmail_handoff::HandoffClock;
#[cfg(target_os = "linux")]
use provider_connections::{
    gmail::{ClaimedMailAuthority, GuardedDeliveryOutcome, MailCustodyWitness},
    gmail_handoff::{HandoffRefusal, MailHandoff},
};

#[derive(Serialize)]
pub(crate) struct Choices {
    models: Vec<ModelChoice>,
    accounts: Vec<AccountChoice>,
}

#[derive(Serialize)]
struct ModelChoice {
    id: String,
    generation: String,
    label: String,
    destination: String,
    local: bool,
}

#[derive(Serialize)]
struct AccountChoice {
    id: String,
    generation: String,
    label: String,
}

pub(super) struct Connections<'a> {
    root: &'a Path,
    goal: &'a str,
    vault: SystemVault,
    #[cfg(test)]
    receiver: Option<&'a provider_connections::campaign_fixture::Receiver>,
    #[cfg(all(test, target_os = "linux"))]
    admission_pause: Option<private_sqlite::MailAdmissionPhase>,
    #[cfg(all(test, target_os = "linux"))]
    legacy_transport_fixture: bool,
    #[cfg(test)]
    earlier_approval_offer: bool,
}

impl<'a> Connections<'a> {
    pub fn new(root: &'a Path, goal: &'a str) -> Self {
        Self {
            root,
            goal,
            vault: SystemVault::default(),
            #[cfg(test)]
            receiver: None,
            #[cfg(all(test, target_os = "linux"))]
            admission_pause: None,
            #[cfg(all(test, target_os = "linux"))]
            legacy_transport_fixture: false,
            #[cfg(test)]
            earlier_approval_offer: false,
        }
    }

    #[cfg(test)]
    pub(super) fn with_receiver(
        root: &'a Path,
        goal: &'a str,
        receiver: &'a provider_connections::campaign_fixture::Receiver,
    ) -> Self {
        Self {
            receiver: Some(receiver),
            ..Self::new(root, goal)
        }
    }

    /// Make an approval for one employer, as versions which offered it saved it.
    #[cfg(test)]
    pub(super) fn offering_one_employer(self) -> Self {
        Self {
            earlier_approval_offer: true,
            ..self
        }
    }

    /// Compare the earlier stock SQLite pager and transport on an isolated
    /// synthetic receiver. This does not qualify the installed history writer.
    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn legacy_transport_fixture(
        root: &'a Path,
        goal: &'a str,
        receiver: &'a provider_connections::campaign_fixture::Receiver,
    ) -> Self {
        Self {
            legacy_transport_fixture: true,
            ..Self::with_receiver(root, goal, receiver)
        }
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn with_admission_pause(
        mut self,
        phase: private_sqlite::MailAdmissionPhase,
    ) -> Self {
        self.admission_pause = Some(phase);
        self
    }

    fn catalog(&self) -> Result<ProviderStore> {
        let path = self.root.join(CATALOG);
        if !path.is_file() {
            return Err(AgentError::new("connection_unavailable"));
        }
        ProviderStore::open(&path).map_err(connection_error)
    }

    pub fn choices(&self) -> Result<Choices> {
        let mut choices = Choices {
            models: Vec::new(),
            accounts: Vec::new(),
        };
        if let Some((model, generation)) =
            crate::model_proposals::preference_selection(self.root, self.goal)
                .map_err(|_| AgentError::new("model_unavailable"))?
        {
            choices.models.push(ModelChoice {
                generation,
                id: model.identity,
                label: model.name,
                destination: format!("127.0.0.1:{}", model.port),
                local: true,
            });
        }
        let catalog = self.root.join(CATALOG);
        let entries = ProviderStore::read_snapshot(&catalog).map_err(connection_error)?;
        if !entries.is_empty()
            && ProviderStore::read_catalog_state(&catalog).map_err(connection_error)?
                == CatalogState::LegacyReconnectionRequired
        {
            return Ok(choices);
        }
        for item in entries {
            if item.state == "unsupported" || item.state == "revocationUnconfirmed" {
                continue;
            }
            if item.kind == "gmailSend" {
                choices.accounts.push(AccountChoice {
                    id: item.id.to_string(),
                    generation: item.generation.to_string(),
                    label: item
                        .account_label
                        .ok_or(AgentError::new("connection_unavailable"))?,
                });
                continue;
            }
            let Some(label) = item.model else {
                continue;
            };
            let (destination, local) = match item.kind {
                "localServer" => (
                    item.endpoint
                        .and_then(|value| value.strip_prefix("http://").map(str::to_owned))
                        .ok_or(AgentError::new("connection_unavailable"))?,
                    true,
                ),
                "apiKey" => ("api.openai.com".into(), false),
                "officialCli" => ("GitHub Copilot at github.com".into(), false),
                _ => continue,
            };
            choices.models.push(ModelChoice {
                id: item.id.to_string(),
                generation: item.generation.to_string(),
                label,
                destination,
                local,
            });
        }
        Ok(choices)
    }

    fn model(&self, id: &str, generation: &str) -> Result<ProviderConnection> {
        let (id, generation) = binding(id, generation)?;
        self.catalog()?
            .resolve(id, generation)
            .map_err(connection_error)
    }

    fn gmail(&self, id: &str, generation: &str) -> Result<GmailAccount> {
        let (id, generation) = binding(id, generation)?;
        self.catalog()?
            .resolve_gmail(id, generation)
            .map_err(connection_error)
    }

    async fn verify_gmail(&self, account: &GmailAccount, observation: Operation) -> Result<()> {
        #[cfg(test)]
        if let Some(receiver) = self.receiver {
            return receiver.verify_account().await.map_err(verification_error);
        }
        gmail::verify_account_observed(account, &self.vault, &|kind| {
            observation.observe_request(kind)
        })
        .await
        .map_err(verification_error)
    }

    fn local(&self) -> LocalModelAdapter<'_> {
        LocalModelAdapter {
            root: self.root,
            goal: self.goal,
        }
    }
}

fn binding(id: &str, generation: &str) -> Result<(Uuid, Uuid)> {
    uuid(id)?;
    uuid(generation)?;
    Ok((
        Uuid::parse_str(id).map_err(|_| AgentError::new("validation"))?,
        Uuid::parse_str(generation).map_err(|_| AgentError::new("validation"))?,
    ))
}

fn connection_error(error: Failure) -> AgentError {
    AgentError::new(match error {
        Failure::Disconnected => "connection_changed",
        Failure::VaultUnavailable => "vault_unavailable",
        Failure::Unsupported => "connection_unsupported",
        _ => "connection_unavailable",
    })
}

/// Why Google could not confirm the sign-in of a saved Gmail account.
fn verification_error(error: Failure) -> AgentError {
    match error {
        Failure::Refused => AgentError::new("sign_in_refused"),
        Failure::Unavailable | Failure::Timeout => AgentError::new("account_unavailable"),
        other => connection_error(other),
    }
}

fn sender_key(account: &GmailAccount) -> String {
    sha_hex(format!("gmail:{}", account.google_subject).as_bytes())
}

fn claimed_email(message: Envelope, account: &GmailAccount, attempt_id: Uuid) -> ClaimedEmail {
    ClaimedEmail {
        account_id: account.id,
        account_generation: account.generation,
        attempt_id,
        message_id: message.message_id,
        recipient: message.recipient,
        subject: message.subject,
        body: message.body,
        expires_at: message.expires_at.map(std::time::SystemTime::from),
        attachments: message
            .attachments
            .into_iter()
            .map(|file| gmail::Attachment {
                filename: file.name,
                content_type: file.content_type.into(),
                bytes: file.bytes,
            })
            .collect(),
    }
}

#[cfg(target_os = "linux")]
struct MailFenceFailure(HandoffRefusal);

#[cfg(target_os = "linux")]
impl From<private_sqlite::PrivateStoreUnavailable> for MailFenceFailure {
    fn from(_: private_sqlite::PrivateStoreUnavailable) -> Self {
        Self(HandoffRefusal::AuthorityUnproved)
    }
}

#[cfg(target_os = "linux")]
fn with_admitted_mail_history<T, E: From<private_sqlite::PrivateStoreUnavailable>>(
    root: &Path,
    read: impl FnOnce(&private_sqlite::HeldMailSnapshots<'_>) -> std::result::Result<T, E>,
) -> std::result::Result<T, E> {
    use super::history_storage::LegacyHistoryAdmission;
    use private_sqlite::PrivateStoreUnavailable;
    let admission = LegacyHistoryAdmission::acquire(root)
        .map_err(|_| PrivateStoreUnavailable)?
        .ok_or(PrivateStoreUnavailable)?;
    let result = private_sqlite::with_existing_mail_snapshots(root, read)?;
    admission.check().map_err(|_| PrivateStoreUnavailable)?;
    Ok(result)
}

#[cfg(target_os = "linux")]
struct ClaimedApplicationMail<'a> {
    root: &'a Path,
    goal: &'a str,
    attempt: &'a str,
    original: &'a OriginalMailAuthority,
    account: &'a GmailAccount,
    files: &'a private_sqlite::MailStoreBinding,
    original_gate: MailHandoff,
}

#[cfg(target_os = "linux")]
impl ClaimedMailAuthority for ClaimedApplicationMail<'_> {
    fn with_current<T>(
        &self,
        action: impl FnOnce(&MailCustodyWitness<'_>) -> T,
    ) -> std::result::Result<T, HandoffRefusal> {
        with_admitted_mail_history(self.root, |held| {
            if !held.matches_original_stores(self.files)? {
                return Err(MailFenceFailure(HandoffRefusal::AuthorityUnproved));
            }
            let current = self
                .original
                .current(held.history(), self.goal, self.attempt)
                .map_err(|_| MailFenceFailure(HandoffRefusal::AuthorityUnproved))?;
            let account = ProviderStore::resolve_current_gmail_catalog(
                held.catalog(),
                self.account.id,
                self.account.generation,
            );
            held.verify()?;
            match account {
                Ok(account) if account == *self.account && current => (),
                Ok(account) if account == *self.account => return Err(self.authority_ended()),
                Err(Failure::Disconnected) => return Err(self.authority_ended()),
                _ => return Err(MailFenceFailure(HandoffRefusal::AuthorityUnproved)),
            }
            let verify = || held.verify().map_err(|_| HandoffRefusal::AuthorityUnproved);
            Ok(action(&verify))
        })
        .map_err(|failure: MailFenceFailure| failure.0)
    }
}

#[cfg(target_os = "linux")]
impl ClaimedApplicationMail<'_> {
    fn authority_ended(&self) -> MailFenceFailure {
        MailFenceFailure(if self.original_gate.original_window_open() {
            HandoffRefusal::AuthorityEnded
        } else {
            HandoffRefusal::AuthorityUnproved
        })
    }
}

fn mail_outcome(response: DeliveryOutcome) -> MailResult {
    match response {
        DeliveryOutcome::Sent { provider_ref } => MailResult::Sent(provider_ref),
        DeliveryOutcome::NotSent => MailResult::NotSent,
        DeliveryOutcome::NotConnected => MailResult::NotConnected,
        DeliveryOutcome::Uncertain => MailResult::Uncertain,
    }
}

impl Mail for Connections<'_> {
    #[cfg(target_os = "linux")]
    fn expiring_ready(&self) -> bool {
        #[cfg(test)]
        if self.earlier_approval_offer {
            return true;
        }
        with_admitted_mail_history(self.root, |held| {
            ProviderStore::verify_current_gmail_catalog(held.catalog())
                .map_err(|_| private_sqlite::PrivateStoreUnavailable)?;
            held.verify()?;
            #[cfg(test)]
            if self.legacy_transport_fixture && self.receiver.is_some() {
                return Ok::<_, private_sqlite::PrivateStoreUnavailable>(true);
            }
            Ok::<_, private_sqlite::PrivateStoreUnavailable>(held.supports_finite_admission())
        })
        .unwrap_or(false)
    }

    #[cfg(not(target_os = "linux"))]
    fn expiring_ready(&self) -> bool {
        #[cfg(test)]
        if self.earlier_approval_offer {
            return true;
        }
        false
    }

    #[cfg(target_os = "linux")]
    fn commit_expiring_claim(
        &self,
        tx: rusqlite::Transaction<'_>,
        message: &mut Envelope,
        verification: &ExpiringAccountVerification,
        clock: HandoffClock,
    ) -> Result<()> {
        use private_sqlite::{MailAdmissionClock as Sample, MailAdmissionCommit as Commit};

        let unknown = || AgentError::new("write_outcome_unknown");
        let cutoff = std::time::SystemTime::from(message.expires_at.ok_or_else(unknown)?);
        let attempt = Uuid::parse_str(&message.attempt_id).map_err(|_| unknown())?;
        if message.authority.is_none() {
            return Err(unknown());
        }
        let verified = verification.native.as_ref().ok_or_else(unknown)?;
        let (id, generation) = binding(&message.account.id, &message.account.generation)?;
        if (id, generation) != (verified.account.id, verified.account.generation)
            || sender_key(&verified.account) != message.account.sender_key
            || verified.account.label != message.account.label
        {
            return Err(AgentError::new("account_changed"));
        }
        let deadline = MailHandoff::new(attempt, Some(cutoff), clock);
        let commit = private_sqlite::with_original_mail_catalog(
            self.root,
            &verified.stores,
            |catalog, current| {
                let account = ProviderStore::resolve_current_gmail_catalog(catalog, id, generation)
                    .map_err(|_| private_sqlite::PrivateStoreUnavailable)?;
                if account != verified.account || !current() {
                    return Err(private_sqlite::PrivateStoreUnavailable);
                }
                Ok(private_sqlite::commit_mail_admission(
                    tx,
                    self.root,
                    &verified.stores,
                    |_phase| {
                        #[cfg(test)]
                        if self.admission_pause == Some(_phase) {
                            let remaining = cutoff
                                .duration_since(std::time::SystemTime::now())
                                .unwrap_or_default();
                            if remaining > std::time::Duration::from_secs(8) {
                                return Sample::Unproved;
                            }
                            std::thread::sleep(remaining + std::time::Duration::from_millis(30));
                        }
                        if !current() {
                            return Sample::Unproved;
                        }
                        match deadline.original_window() {
                            Ok(()) => Sample::Open,
                            Err(HandoffRefusal::Expired) => Sample::Expired,
                            _ => Sample::Unproved,
                        }
                    },
                ))
            },
        )
        .map_err(|_| unknown())?;
        message.native_admission = Some(match commit {
            Commit::Timely(history) => NativeMailAdmission::Timely { history, clock },
            Commit::RolledBackAtCutoff(history) => NativeMailAdmission::RolledBackAtCutoff(history),
            Commit::FinalizedWithoutTimelyProof | Commit::OutcomeUnproved => return Err(unknown()),
        });
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn verify_expiring_admission(&self, message: &Envelope) -> Result<()> {
        let unknown = || AgentError::new("write_outcome_unknown");
        let history = match message.native_admission.as_ref().ok_or_else(unknown)? {
            NativeMailAdmission::Timely { .. } => return Ok(()),
            NativeMailAdmission::RolledBackAtCutoff(history) => history,
        };
        let original = message.authority.as_ref().ok_or_else(unknown)?;
        let verified = message
            .verified_expiring_account
            .as_ref()
            .ok_or_else(unknown)?;
        let old = with_admitted_mail_history(self.root, |held| {
            if !held.matches_history(history)? || !held.matches_original_stores(&verified.stores)? {
                return Ok(false);
            }
            original
                .rolled_back(held.history(), self.goal, &message.attempt_id)
                .map_err(|_| private_sqlite::PrivateStoreUnavailable)
        });
        if matches!(old, Ok(true)) {
            Err(AgentError::new("mandate_expired"))
        } else {
            Err(unknown())
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn commit_expiring_claim(
        &self,
        _tx: rusqlite::Transaction<'_>,
        _message: &mut Envelope,
        _verification: &super::delivery::ExpiringAccountVerification,
        _clock: HandoffClock,
    ) -> Result<()> {
        Err(AgentError::new("mail_authority_unavailable"))
    }

    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        let configured = self.gmail(id, generation)?;
        Ok(Account {
            id: configured.id.to_string(),
            generation: configured.generation.to_string(),
            sender_key: sender_key(&configured),
            label: configured.label,
        })
    }

    /// The sender identity is not listed. A new generation is made for every
    /// saved sign-in, so it stands for the record which was approved.
    fn saved_account(&self, approved: &Account) -> Result<()> {
        let path = self.root.join(CATALOG);
        let older = ProviderStore::read_catalog_state(&path).map_err(connection_error)?
            == CatalogState::LegacyReconnectionRequired;
        let saved = ProviderStore::read_snapshot(&path).map_err(connection_error)?;
        let held = !older
            && saved.iter().any(|item| {
                item.kind == "gmailSend"
                    && item.state != "revocationUnconfirmed"
                    && item.id.to_string() == approved.id
                    && item.generation.to_string() == approved.generation
                    && item.account_label.as_deref() == Some(approved.label.as_str())
            });
        if !held {
            return Err(AgentError::new("connection_changed"));
        }
        Ok(())
    }

    async fn verify(&self, selected: &Account) -> Result<()> {
        self.verify_observed(selected, Operation::default()).await
    }

    async fn verify_observed(&self, selected: &Account, observation: Operation) -> Result<()> {
        observation.preflight_entered();
        let account = self.gmail(&selected.id, &selected.generation)?;
        if sender_key(&account) != selected.sender_key || account.label != selected.label {
            return Err(AgentError::new("account_changed"));
        }
        self.verify_gmail(&account, observation).await
    }

    #[cfg(target_os = "linux")]
    async fn verify_expiring(&self, selected: &Account) -> Result<ExpiringAccountVerification> {
        let (id, generation) = binding(&selected.id, &selected.generation)?;
        let verified = with_admitted_mail_history(self.root, |held| {
            let account =
                ProviderStore::resolve_current_gmail_catalog(held.catalog(), id, generation)
                    .map_err(|_| private_sqlite::PrivateStoreUnavailable)?;
            if sender_key(&account) != selected.sender_key || account.label != selected.label {
                return Err(private_sqlite::PrivateStoreUnavailable);
            }
            let stores = held.retain_original_stores()?;
            Ok(VerifiedNativeMailAccount { account, stores })
        })
        .map_err(|_| AgentError::new("account_unavailable"))?;
        self.verify_gmail(&verified.account, Operation::default())
            .await?;
        Ok(ExpiringAccountVerification {
            native: Some(verified),
            #[cfg(test)]
            legacy_transport_root: (self.legacy_transport_fixture && self.receiver.is_some())
                .then(|| self.root.to_owned()),
        })
    }

    async fn send(&self, message: Envelope) -> MailResult {
        self.send_observed(message, Operation::default()).await
    }

    async fn send_observed(&self, message: Envelope, observation: Operation) -> MailResult {
        observation.dispatch_entered();
        if message.authority.is_some() {
            return MailResult::Uncertain;
        }
        let Ok(account) = self.gmail(&message.account.id, &message.account.generation) else {
            return MailResult::NotSent;
        };
        if sender_key(&account) != message.account.sender_key
            || account.label != message.account.label
            || message
                .expires_at
                .is_some_and(|expiry| expiry <= time::OffsetDateTime::now_utc())
        {
            return MailResult::NotSent;
        }
        let Ok(attempt_id) = Uuid::parse_str(&message.attempt_id) else {
            return MailResult::NotSent;
        };
        let email = claimed_email(message, &account, attempt_id);
        #[cfg(test)]
        let response = match self.receiver {
            Some(receiver) => receiver.send(&email).await,
            None => {
                gmail::send_claimed_observed(&account, &email, &self.vault, &|kind| {
                    observation.observe_request(kind)
                })
                .await
            }
        };
        #[cfg(not(test))]
        let response = gmail::send_claimed_observed(&account, &email, &self.vault, &|kind| {
            observation.observe_request(kind)
        })
        .await;
        mail_outcome(response)
    }

    #[cfg(not(target_os = "linux"))]
    async fn send_expiring(&self, _message: Envelope) -> MailResult {
        MailResult::Uncertain
    }

    #[cfg(target_os = "linux")]
    async fn send_expiring(&self, mut message: Envelope) -> MailResult {
        let (
            Some(original),
            Some(NativeMailAdmission::Timely { history, clock }),
            Some(verified),
            Some(cutoff),
            Ok(attempt_id),
            Ok((id, generation)),
        ) = (
            message.authority.take(),
            message.native_admission.take(),
            message.verified_expiring_account.take(),
            message.expires_at,
            Uuid::parse_str(&message.attempt_id),
            binding(&message.account.id, &message.account.generation),
        )
        else {
            return MailResult::Uncertain;
        };
        let attempt = message.attempt_id.clone();
        let source = with_admitted_mail_history(self.root, |held| {
            if !held.matches_history(&history)?
                || !held.matches_original_stores(&verified.stores)?
            {
                return Err(private_sqlite::PrivateStoreUnavailable);
            }
            let account =
                ProviderStore::resolve_current_gmail_catalog(held.catalog(), id, generation)
                    .map_err(|_| private_sqlite::PrivateStoreUnavailable)?;
            if account != verified.account {
                return Err(private_sqlite::PrivateStoreUnavailable);
            }
            Ok(())
        });
        if source.is_err() {
            return MailResult::Uncertain;
        }
        let VerifiedNativeMailAccount { account, stores } = verified;
        let cutoff = Some(std::time::SystemTime::from(cutoff));
        let authority = ClaimedApplicationMail {
            root: self.root,
            goal: self.goal,
            attempt: &attempt,
            original: &original,
            account: &account,
            files: &stores,
            original_gate: MailHandoff::new(attempt_id, cutoff, clock),
        };
        let gate = MailHandoff::new(attempt_id, cutoff, clock);
        let email = claimed_email(message, &account, attempt_id);
        #[cfg(test)]
        let response = match self.receiver {
            Some(receiver) => {
                receiver
                    .send_with_handoff(&account, &email, gate, &authority)
                    .await
            }
            None => {
                gmail::send_claimed_with_handoff(&account, &email, &self.vault, gate, &authority)
                    .await
            }
        };
        #[cfg(not(test))]
        let response =
            gmail::send_claimed_with_handoff(&account, &email, &self.vault, gate, &authority).await;
        match response {
            GuardedDeliveryOutcome::Delivery(result) => mail_outcome(result),
            GuardedDeliveryOutcome::HandoffRefused(reason) => MailResult::HandoffRefused(reason),
            GuardedDeliveryOutcome::ExpiredBeforeHandoff(proof) => {
                MailResult::ExpiredBeforeHandoff { proof, original }
            }
            GuardedDeliveryOutcome::ClassificationTimedOut
            | GuardedDeliveryOutcome::OuterTimedOut => MailResult::Uncertain,
        }
    }

    async fn reconcile(&self, lookup: Lookup) -> MailResult {
        // The send-only grant cannot search Sent mail, including by Message-ID.
        if lookup.message_id != format!("<{}@application.kareero.local>", lookup.attempt_id)
            || self
                .account(&lookup.account.id, &lookup.account.generation)
                .is_err()
        {
            return MailResult::Uncertain;
        }
        match gmail::reconcile_without_mail_read() {
            DeliveryOutcome::Sent { provider_ref } => MailResult::Sent(provider_ref),
            _ => MailResult::Uncertain,
        }
    }
}

impl Model for Connections<'_> {
    fn check(&self, goal: &str, id: &str, generation: &str) -> Result<()> {
        if goal != self.goal {
            return Err(AgentError::new("model_changed"));
        }
        if generation.starts_with("local:") {
            return self.local().check(goal, id, generation);
        }
        self.model(id, generation).map(|_| ())
    }

    async fn complete(
        &self,
        request: ModelRequest,
    ) -> std::result::Result<ModelReply, ModelFailure> {
        if request.generation.starts_with("local:") {
            return self.local().complete(request).await;
        }
        let connection = self
            .model(&request.model_id, &request.generation)
            .map_err(|_| ModelFailure::Unavailable)?;
        let mut context: serde_json::Value =
            serde_json::from_str(&request.context).map_err(|_| ModelFailure::InvalidOutput)?;
        let instruction = if request.reviewed_search {
            request.system.to_owned()
        } else if request.reply_only {
            AGENT_FINAL_QUESTION.to_owned()
        } else {
            context
                .as_object_mut()
                .and_then(|object| object.remove("instruction"))
                .and_then(|value| value.as_str().map(str::to_owned))
                .ok_or(ModelFailure::InvalidOutput)?
        };
        let turn = ModelTurn {
            instruction,
            context,
        };
        let response = if request.reply_only {
            generation::generate_reply(&connection, &turn, &self.vault).await
        } else {
            generation::generate(&connection, &turn, &self.vault).await
        }
        .map_err(|error| match error {
            Failure::Disconnected | Failure::Timeout | Failure::Unavailable => {
                ModelFailure::Disconnected
            }
            Failure::UnusableOutput => ModelFailure::InvalidOutput,
            _ => ModelFailure::Unavailable,
        })?;
        let tools = response
            .proposals
            .into_iter()
            .map(|proposal| serde_json::value::to_raw_value(&proposal))
            .collect::<std::result::Result<_, _>>()
            .map_err(|_| ModelFailure::InvalidOutput)?;
        Ok(ModelReply {
            reply: response.reply,
            tools,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_trouble_with_the_saved_sign_in_has_its_own_code() {
        for (failure, code) in [
            (Failure::Unavailable, "account_unavailable"),
            (Failure::Timeout, "account_unavailable"),
            (Failure::Refused, "sign_in_refused"),
            (Failure::VaultUnavailable, "vault_unavailable"),
            (Failure::Disconnected, "connection_changed"),
        ] {
            assert_eq!(verification_error(failure).code, code);
        }
    }
}
