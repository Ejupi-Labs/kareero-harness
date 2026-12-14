//! A fixed synthetic account and route for the isolated installed observation carrier.
use super::*;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};

pub const RECIPIENT: &str = "receiver@example.invalid";
pub const SUBJECT: &str = "Synthetic mail observation";
pub const BODY: &str = "This message is generated only for local mail observation.";
const SENDER: &str = "sender@example.invalid";
const SUBJECT_ID: &str = "local-mail-observation";

pub struct LocalCalibration {
    account: GmailAccount,
    receiver: TcpListener,
    unavailable_vault: bool,
}

impl LocalCalibration {
    pub fn from_bound_receiver(receiver: TcpListener, unavailable_vault: bool) -> Result<Self> {
        let SocketAddr::V4(address) = receiver.local_addr().map_err(|_| Failure::Refused)? else {
            return Err(Failure::Refused);
        };
        if *address.ip() != Ipv4Addr::LOCALHOST || address.port() < 1024 {
            return Err(Failure::Refused);
        }
        Ok(Self {
            account: GmailAccount {
                id: Uuid::new_v4(),
                generation: Uuid::new_v4(),
                google_subject: SUBJECT_ID.into(),
                label: SENDER.into(),
                client_id: "synthetic.apps.googleusercontent.com".into(),
                client_secret: None,
                refresh_token: SecretRef::fresh(),
            },
            receiver,
            unavailable_vault,
        })
    }

    pub fn account(&self) -> &GmailAccount {
        &self.account
    }

    fn urls(&self) -> Result<[String; 3]> {
        let port = self
            .receiver
            .local_addr()
            .map_err(|_| Failure::Refused)?
            .port();
        let root = format!("http://127.0.0.1:{port}");
        Ok([
            format!("{root}/token"),
            format!("{root}/userinfo"),
            format!("{root}/gmail/v1/users/me/messages/send"),
        ])
    }

    pub async fn verify(&self, observe: &(dyn Fn(RequestObservation) + Sync)) -> Result<()> {
        let [token, userinfo, send] = self.urls()?;
        let endpoints = Endpoints {
            token: &token,
            userinfo: &userinfo,
            send: &send,
        };
        checked_access_token(
            &self.account,
            self,
            &client()?,
            &endpoints,
            None,
            None,
            observe,
        )
        .await
        .map(|_| ())
    }

    pub async fn send(
        &self,
        message: &ClaimedEmail,
        observe: &(dyn Fn(RequestObservation) + Sync),
    ) -> DeliveryOutcome {
        if message.recipient != RECIPIENT
            || message.subject != SUBJECT
            || message.body != BODY
            || message.account_id != self.account.id
            || message.account_generation != self.account.generation
            || message.attachments.len() != 2
            || message.attachments.iter().zip(["CV.docx", "Cover letter.docx"]).any(|(file, expected)| {
                file.filename != expected
                    || file.content_type != "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                    || file.bytes.is_empty()
                    || file.bytes.len() > MAX_REPLY
            })
        {
            return DeliveryOutcome::NotSent;
        }
        let Ok([token, userinfo, send]) = self.urls() else {
            return DeliveryOutcome::NotSent;
        };
        let endpoints = Endpoints {
            token: &token,
            userinfo: &userinfo,
            send: &send,
        };
        send_with_observer(&self.account, message, self, &endpoints, observe).await
    }
}

impl Vault for LocalCalibration {
    fn put(&self, _: &SecretRef, _: &[u8]) -> Result<()> {
        Err(Failure::Refused)
    }

    fn get(&self, id: &SecretRef) -> Result<Zeroizing<Vec<u8>>> {
        if self.unavailable_vault || id != &self.account.refresh_token {
            return Err(Failure::VaultUnavailable);
        }
        Ok(Zeroizing::new(b"local-calibration-refresh".to_vec()))
    }

    fn remove(&self, _: &SecretRef) -> Result<()> {
        Err(Failure::Refused)
    }
}
