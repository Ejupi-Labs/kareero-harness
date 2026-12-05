//! Development-only HTTP transport. All credentials are synthetic and all requests use IPv4 loopback.
use crate::{
    Failure, Result,
    config::{ProviderConnection, ProviderRoute, ProviderStore},
    discovery::{self, DiscoveryOutcome, DiscoveryRequest},
    gmail::{self, ClaimedEmail, DeliveryOutcome, Endpoints, GmailAccount},
    greenhouse::{self, VerifyOutcome, VerifyRequest},
    vault::{SecretRef, Vault},
};
use std::path::Path;
use uuid::Uuid;
use zeroize::Zeroizing;

pub const SOURCE: &str = "https://boards.greenhouse.io/synthetic/jobs/42";
const REFRESH: &[u8] = b"synthetic-refresh";
const KEY: &[u8] = b"synthetic-discovery-key";

pub struct Receiver {
    pub provider: ProviderConnection,
    pub account: GmailAccount,
    key: SecretRef,
    port: u16,
}

impl Receiver {
    /// Reopen only the original synthetic catalog for a fresh GUI process.
    pub fn reopen(catalog: &Path, port: u16, ids: [Uuid; 4]) -> Result<Self> {
        if port < 1024 || !catalog.is_file() {
            return Err(Failure::InvalidInput);
        }
        let store = ProviderStore::open(catalog)?;
        let provider = store.resolve(ids[0], ids[1])?;
        let account = store.resolve_gmail(ids[2], ids[3])?;
        let ProviderRoute::OpenAiApi {
            model,
            credential_ref,
        } = &provider.route
        else {
            return Err(Failure::InvalidInput);
        };
        if model != "gpt-6.2-sol"
            || account.google_subject != "synthetic-subject"
            || account.label != "sender@example.invalid"
            || account.client_id != "synthetic.apps.googleusercontent.com"
        {
            return Err(Failure::InvalidInput);
        }
        let key = SecretRef::parse(credential_ref)?;
        Ok(Self {
            provider,
            account,
            key,
            port,
        })
    }

    pub fn configure(catalog: &Path, port: u16) -> Result<Self> {
        if port < 1024 || catalog.exists() {
            return Err(Failure::InvalidInput);
        }
        let key = SecretRef::fresh();
        let provider = ProviderConnection {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            route: ProviderRoute::OpenAiApi {
                model: "gpt-6.2-sol".into(),
                credential_ref: key.id(),
            },
        };
        let account = GmailAccount {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            google_subject: "synthetic-subject".into(),
            label: "sender@example.invalid".into(),
            client_id: "synthetic.apps.googleusercontent.com".into(),
            client_secret: None,
            refresh_token: SecretRef::fresh(),
        };
        let mut store = ProviderStore::open(catalog)?;
        store.save(&provider, None)?;
        store.save_gmail(&account, None)?;
        Ok(Self {
            provider,
            account,
            key,
            port,
        })
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    pub async fn discover(&self, request: DiscoveryRequest) -> DiscoveryOutcome {
        discovery::discover_with_transport(
            self.provider.clone(),
            self,
            request,
            |client, mut wire| async move {
                assert_eq!(wire.url().as_str(), "https://api.openai.com/v1/responses");
                *wire.url_mut() = self.url("/v1/responses").parse().unwrap();
                client.execute(wire).await
            },
        )
        .await
    }

    pub async fn verify_posting(&self, request: VerifyRequest) -> VerifyOutcome {
        if !matches!(
            request.source_url.as_str(),
            SOURCE
                | "https://boards.greenhouse.io/synthetic/jobs/40"
                | "https://boards.greenhouse.io/synthetic/jobs/41"
                | "https://boards.greenhouse.io/synthetic/jobs/43"
                | "https://boards.greenhouse.io/breadworks/jobs/43"
                | "https://boards.greenhouse.io/synthetic/jobs/44"
                | "https://boards.greenhouse.io/synthetic/jobs/45"
                | "https://boards.greenhouse.io/synthetic/jobs/46"
                | "https://boards.greenhouse.io/synthetic/jobs/47"
        ) {
            return VerifyOutcome::Refused;
        }
        greenhouse::verify_over_loopback(&request, self.port).await
    }

    pub async fn verify_account(&self) -> Result<()> {
        let (token, userinfo, send) = (
            self.url("/token"),
            self.url("/userinfo"),
            self.url("/gmail/v1/users/me/messages/send"),
        );
        let endpoints = Endpoints {
            token: &token,
            userinfo: &userinfo,
            send: &send,
        };
        gmail::access_token(&self.account, self, &gmail::client()?, &endpoints)
            .await
            .map(|_| ())
    }

    pub async fn send(&self, message: &ClaimedEmail) -> DeliveryOutcome {
        let (token, userinfo, send) = (
            self.url("/token"),
            self.url("/userinfo"),
            self.url("/gmail/v1/users/me/messages/send"),
        );
        let endpoints = Endpoints {
            token: &token,
            userinfo: &userinfo,
            send: &send,
        };
        gmail::send_with(&self.account, message, self, &endpoints).await
    }
}

impl Vault for Receiver {
    fn put(&self, _: &SecretRef, _: &[u8]) -> Result<()> {
        Err(Failure::Refused)
    }
    fn get(&self, id: &SecretRef) -> Result<Zeroizing<Vec<u8>>> {
        let bytes = if id == &self.key {
            KEY
        } else if id == &self.account.refresh_token {
            REFRESH
        } else {
            return Err(Failure::VaultUnavailable);
        };
        Ok(Zeroizing::new(bytes.to_vec()))
    }
    fn remove(&self, _: &SecretRef) -> Result<()> {
        Err(Failure::Refused)
    }
}
