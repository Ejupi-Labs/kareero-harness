//! Development-only HTTP transport. All credentials are synthetic and all requests use IPv4 loopback.
use crate::{
    Failure, Result,
    config::{ProviderConnection, ProviderRoute, ProviderStore},
    discovery::{self, DiscoveryOutcome, DiscoveryRequest},
    gmail::{
        self, ClaimedEmail, ClaimedMailAuthority, DeliveryOutcome, Endpoints, GmailAccount,
        GuardedDeliveryOutcome,
    },
    gmail_handoff::MailHandoff,
    greenhouse::{self, ReportedPage, VerifyOutcome, VerifyRequest},
    vault::{SecretRef, Vault},
};
use std::{path::Path, sync::Mutex, time::SystemTime};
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
    handoff_observations: Mutex<Vec<MailHandoffObservation>>,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailHandoffObservation {
    attempt_id: Uuid,
    identity_accepted_unix_ns: Option<u64>,
    message_accepted_unix_ns: Option<u64>,
    connector_completed_unix_ns: u64,
}

fn unix_ns(time: SystemTime) -> u64 {
    let elapsed = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("ordinary fixture time");
    u64::try_from(elapsed.as_nanos()).expect("bounded fixture time")
}

impl Receiver {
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
            handoff_observations: Mutex::new(Vec::new()),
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

    pub async fn verify_posting_with_page(
        &self,
        request: VerifyRequest,
    ) -> (VerifyOutcome, Option<ReportedPage>) {
        // One full page of excluded jobs, a full eligible page, a final result
        // and a job still awaiting confirmation. Only this loopback fixture expands.
        if !(42..=83).any(|posting| {
            request.source_url == format!("https://boards.greenhouse.io/synthetic/jobs/{posting}")
        }) {
            return (VerifyOutcome::Refused, None);
        }
        greenhouse::verify_page_over_loopback(&request, self.port).await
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

    pub async fn send_with_handoff(
        &self,
        account: &GmailAccount,
        message: &ClaimedEmail,
        cutoff: MailHandoff,
        authority: &impl ClaimedMailAuthority,
    ) -> GuardedDeliveryOutcome {
        if account != &self.account {
            return GuardedDeliveryOutcome::Delivery(DeliveryOutcome::NotSent);
        }
        let token = self.url("/token");
        let userinfo = self.url("/userinfo");
        let send = self.url("/gmail/v1/users/me/messages/send");
        let endpoints = Endpoints {
            token: &token,
            userinfo: &userinfo,
            send: &send,
        };
        let mut observed = gmail::GuardedMailObservations::default();
        let result = gmail::send_with_handoff_at(
            account,
            message,
            self,
            &endpoints,
            cutoff,
            authority,
            &mut observed,
        )
        .await;
        self.handoff_observations
            .lock()
            .unwrap()
            .push(MailHandoffObservation {
                attempt_id: message.attempt_id,
                identity_accepted_unix_ns: observed.identity_accepted_at.map(unix_ns),
                message_accepted_unix_ns: observed.message_accepted_at.map(unix_ns),
                connector_completed_unix_ns: unix_ns(SystemTime::now()),
            });
        result
    }

    pub fn mail_handoff_observations(&self) -> Vec<MailHandoffObservation> {
        self.handoff_observations.lock().unwrap().clone()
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
