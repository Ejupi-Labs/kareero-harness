use super::{
    LocalModelAdapter,
    delivery::{Account, Envelope, Lookup, Mail, MailResult},
    store::sha_hex,
    turns::{Model, ModelFailure, ModelReply, ModelRequest},
    types::{AgentError, Result, uuid},
};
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
}

impl<'a> Connections<'a> {
    pub fn new(root: &'a Path, goal: &'a str) -> Self {
        Self {
            root,
            goal,
            vault: SystemVault::default(),
            #[cfg(all(test, windows, feature = "gui-network-qualification"))]
            receiver: crate::gui_network_qualification::for_profile(root),
            #[cfg(all(test, not(all(windows, feature = "gui-network-qualification"))))]
            receiver: None,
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

fn sender_key(account: &GmailAccount) -> String {
    sha_hex(format!("gmail:{}", account.google_subject).as_bytes())
}

impl Mail for Connections<'_> {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        let configured = self.gmail(id, generation)?;
        Ok(Account {
            id: configured.id.to_string(),
            generation: configured.generation.to_string(),
            sender_key: sender_key(&configured),
            label: configured.label,
        })
    }

    async fn verify(&self, selected: &Account) -> Result<()> {
        let account = self.gmail(&selected.id, &selected.generation)?;
        if sender_key(&account) != selected.sender_key || account.label != selected.label {
            return Err(AgentError::new("account_changed"));
        }
        #[cfg(test)]
        if let Some(receiver) = self.receiver {
            return receiver.verify_account().await.map_err(connection_error);
        }
        gmail::verify_account(&account, &self.vault)
            .await
            .map_err(connection_error)
    }

    async fn send(&self, message: Envelope) -> MailResult {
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
        let email = ClaimedEmail {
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
        };
        #[cfg(test)]
        let response = match self.receiver {
            Some(receiver) => receiver.send(&email).await,
            None => gmail::send_claimed(&account, &email, &self.vault).await,
        };
        #[cfg(not(test))]
        let response = gmail::send_claimed(&account, &email, &self.vault).await;
        match response {
            DeliveryOutcome::Sent { provider_ref } => MailResult::Sent(provider_ref),
            DeliveryOutcome::NotSent => MailResult::NotSent,
            DeliveryOutcome::Uncertain => MailResult::Uncertain,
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
