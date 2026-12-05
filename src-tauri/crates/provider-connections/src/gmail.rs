use std::time::{Duration, Instant, SystemTime};

use base64::{
    Engine as _,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use reqwest::{Client, header};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    Failure, Result,
    config::{ConnectionStatus, ProviderStore},
    vault::{SecretRef, Vault},
};

const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";
const SEND_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages/send";
const MAX_REPLY: usize = 64 * 1024;
const MAX_MAIL: usize = 10 * 1024 * 1024;

pub(crate) struct Endpoints<'a> {
    pub(crate) token: &'a str,
    pub(crate) userinfo: &'a str,
    pub(crate) send: &'a str,
}
const GOOGLE: Endpoints<'static> = Endpoints {
    token: TOKEN_URL,
    userinfo: USERINFO_URL,
    send: SEND_URL,
};

/// Native-only connection. No secret material is serialized into the renderer.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GmailAccount {
    pub id: Uuid,
    pub generation: Uuid,
    pub google_subject: String,
    pub label: String,
    pub client_id: String,
    pub client_secret: Option<SecretRef>,
    pub refresh_token: SecretRef,
}

impl GmailAccount {
    /// Only this projection may cross into the settings renderer.
    pub fn public_status(&self) -> ConnectionStatus {
        ConnectionStatus {
            id: self.id,
            generation: self.generation,
            kind: "gmailSend",
            state: "unavailable",
            model: None,
            endpoint: None,
            credential_present: None,
            account_label: Some(self.label.clone()),
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.id.get_version_num() != 4
            || self.generation.get_version_num() != 4
            || !valid_header(&self.google_subject, 256)
            || !valid_recipient(&self.label)
            || !valid_client_id(&self.client_id)
            || !self.refresh_token.valid()
            || self
                .client_secret
                .as_ref()
                .is_some_and(|reference| !reference.valid())
        {
            return Err(Failure::InvalidInput);
        }
        Ok(())
    }
}

pub struct Attachment {
    pub filename: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

/// The session owner persists its one-use claim before calling the connector.
/// This type is native-only and must never be exposed as a renderer command.
pub struct ClaimedEmail {
    pub account_id: Uuid,
    pub account_generation: Uuid,
    pub attempt_id: Uuid,
    pub message_id: String,
    pub recipient: String,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<Attachment>,
    /// Optional mandate expiry, checked again after token refresh and identity
    /// verification immediately before the Gmail request is admitted.
    pub expires_at: Option<SystemTime>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum DeliveryOutcome {
    Sent { provider_ref: String },
    NotSent,
    Uncertain,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevocationOutcome {
    pub remote_confirmed: bool,
    pub local_secret_removed: bool,
}

pub(crate) fn remove_owned_secrets<V: Vault>(vault: &V, account: &GmailAccount) -> bool {
    let refresh_removed = vault.remove(&account.refresh_token).is_ok();
    let client_removed = account
        .client_secret
        .as_ref()
        .is_none_or(|reference| vault.remove(reference).is_ok());
    refresh_removed && client_removed
}

/// A separate explicit user action: Google may revoke other grants issued to
/// the same project. Local disablement is durable before the network request.
pub async fn revoke_google_grant<V: Vault>(
    store: &mut ProviderStore,
    id: Uuid,
    generation: Uuid,
    vault: &V,
) -> Result<RevocationOutcome> {
    let account = store.begin_google_revocation(id, generation)?;
    let mut confirmed = false;
    if let (Ok(secret), Ok(client)) = (vault.get(&account.refresh_token), client())
        && let Ok(token) = std::str::from_utf8(&secret)
        && let Ok(response) = client
            .post("https://oauth2.googleapis.com/revoke")
            .form(&[("token", token)])
            .send()
            .await
    {
        confirmed = response.status().is_success();
    }
    let removed = remove_owned_secrets(vault, &account);
    if confirmed {
        store.confirm_google_revocation(id)?;
    }
    Ok(RevocationOutcome {
        remote_confirmed: confirmed,
        local_secret_removed: removed,
    })
}

pub(crate) fn client() -> Result<Client> {
    Client::builder()
        .tls_backend_native()
        .http1_only()
        .no_proxy()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .pool_max_idle_per_host(0)
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| Failure::Unavailable)
}

pub(crate) async fn bounded(mut response: reqwest::Response) -> Result<Value> {
    if !response.status().is_success() {
        return Err(Failure::Unavailable);
    }
    if response
        .content_length()
        .is_some_and(|n| n > MAX_REPLY as u64)
    {
        return Err(Failure::Unavailable);
    }
    let mut bytes = Zeroizing::new(Vec::new());
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Unavailable)? {
        if chunk.len() > MAX_REPLY.saturating_sub(bytes.len()) {
            return Err(Failure::Unavailable);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| Failure::Unavailable)
}

pub(crate) fn valid_client_id(value: &str) -> bool {
    value.len() <= 256
        && value.ends_with(".apps.googleusercontent.com")
        && value.len() > ".apps.googleusercontent.com".len()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

pub(crate) fn valid_header(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.len() <= max && !value.chars().any(char::is_control)
}

fn valid_recipient(value: &str) -> bool {
    if value.len() > 254 || !value.is_ascii() {
        return false;
    }
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.len() <= 64
        && !domain.is_empty()
        && !domain.contains('@')
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_`{|}~".contains(&b))
        && domain
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains("..")
}

fn valid_message_id(value: &str) -> bool {
    value.len() <= 254
        && value.starts_with('<')
        && value.ends_with('>')
        && valid_recipient(&value[1..value.len() - 1])
}

fn lines(data: &[u8]) -> String {
    let encoded = STANDARD.encode(data);
    let mut out = String::new();
    for chunk in encoded.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(chunk).expect("base64 is ASCII"));
        out.push_str("\r\n");
    }
    out
}

fn encoded_subject(subject: &str) -> String {
    let mut chunks = Vec::new();
    let mut current = String::new();
    for ch in subject.chars() {
        if current.len() + ch.len_utf8() > 45 {
            chunks.push(format!(
                "=?UTF-8?B?{}?=",
                STANDARD.encode(current.as_bytes())
            ));
            current.clear();
        }
        current.push(ch);
    }
    if !current.is_empty() {
        chunks.push(format!(
            "=?UTF-8?B?{}?=",
            STANDARD.encode(current.as_bytes())
        ));
    }
    chunks.join("\r\n ")
}

pub fn supports_attachments<'a>(
    body_bytes: usize,
    attachments: impl ExactSizeIterator<Item = (&'a str, &'a str, usize)>,
) -> bool {
    if attachments.len() > 8 {
        return false;
    }
    let mut total = body_bytes;
    for (name, content_type, length) in attachments {
        let Some(next) = total.checked_add(length) else {
            return false;
        };
        total = next;
        if total > MAX_MAIL
            || !valid_header(name, 128)
            || !name.is_ascii()
            || name.bytes().any(|b| b"\\/\";".contains(&b))
            || !matches!(
                content_type,
                "application/pdf"
                    | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            )
        {
            return false;
        }
    }
    true
}

fn mime(account: &GmailAccount, message: &ClaimedEmail) -> Result<Zeroizing<Vec<u8>>> {
    if account.id != message.account_id
        || account.generation != message.account_generation
        || message.attempt_id.get_version_num() != 4
        || !valid_message_id(&message.message_id)
        || !valid_recipient(&account.label)
        || !valid_recipient(&message.recipient)
        || !valid_header(&message.subject, 512)
        || message.body.is_empty()
        || message.body.len() > 64 * 1024
        || message.body.contains('\0')
        || !supports_attachments(
            message.body.len(),
            message.attachments.iter().map(|file| {
                (
                    file.filename.as_str(),
                    file.content_type.as_str(),
                    file.bytes.len(),
                )
            }),
        )
    {
        return Err(Failure::InvalidInput);
    }
    let boundary = format!("kareero-{}", Uuid::new_v4().simple());
    let mut raw = Zeroizing::new(format!(
        "From: {}\r\nDate: {}\r\nTo: {}\r\nSubject: {}\r\nMessage-ID: {}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"{}\"\r\n\r\n--{}\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}",
        account.label,
        chrono::DateTime::<chrono::Utc>::from(SystemTime::now()).to_rfc2822(),
        message.recipient,
        encoded_subject(&message.subject),
        message.message_id,
        boundary,
        boundary,
        lines(message.body.as_bytes())
    ));
    for a in &message.attachments {
        raw.push_str(&format!("--{boundary}\r\nContent-Type: {}\r\nContent-Disposition: attachment; filename=\"{}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}", a.content_type, a.filename, lines(&a.bytes)));
    }
    raw.push_str(&format!("--{boundary}--\r\n"));
    Ok(Zeroizing::new(raw.as_bytes().to_vec()))
}

pub(crate) async fn access_token<V: Vault>(
    account: &GmailAccount,
    vault: &V,
    client: &Client,
    endpoints: &Endpoints<'_>,
) -> Result<Zeroizing<String>> {
    checked_access_token(account, vault, client, endpoints, None, None).await
}

async fn checked_access_token<V: Vault>(
    account: &GmailAccount,
    vault: &V,
    client: &Client,
    endpoints: &Endpoints<'_>,
    deadline: Option<Instant>,
    check: Option<&(dyn Fn() -> Result<()> + Sync)>,
) -> Result<Zeroizing<String>> {
    account.validate()?;
    let refresh = vault.get(&account.refresh_token)?;
    let refresh = std::str::from_utf8(&refresh).map_err(|_| Failure::VaultUnavailable)?;
    let secret = match &account.client_secret {
        Some(id) => Some(vault.get(id)?),
        None => None,
    };
    let secret = secret
        .as_deref()
        .map(|bytes| std::str::from_utf8(bytes.as_slice()))
        .transpose()
        .map_err(|_| Failure::VaultUnavailable)?;
    let mut form = vec![
        ("client_id", account.client_id.as_str()),
        ("refresh_token", refresh),
        ("grant_type", "refresh_token"),
    ];
    if let Some(value) = secret {
        form.push(("client_secret", value));
    }
    if let Some(check) = check {
        check()?;
    }
    if deadline.is_some_and(|end| Instant::now() >= end) {
        return Err(Failure::Timeout);
    }
    let token = bounded(
        client
            .post(endpoints.token)
            .form(&form)
            .send()
            .await
            .map_err(|_| Failure::Unavailable)?,
    )
    .await?;
    let access = token["access_token"]
        .as_str()
        .filter(|v| valid_header(v, 8192))
        .ok_or(Failure::Unavailable)?;
    let access = Zeroizing::new(access.to_owned());
    let mut authorization = header::HeaderValue::from_str(&format!("Bearer {}", &*access))
        .map_err(|_| Failure::Unavailable)?;
    authorization.set_sensitive(true);
    if let Some(check) = check {
        check()?;
    }
    if deadline.is_some_and(|end| Instant::now() >= end) {
        return Err(Failure::Timeout);
    }
    let identity = bounded(
        client
            .get(endpoints.userinfo)
            .header(header::AUTHORIZATION, authorization)
            .send()
            .await
            .map_err(|_| Failure::Unavailable)?,
    )
    .await?;
    if let Some(check) = check {
        check()?;
    }
    if deadline.is_some_and(|end| Instant::now() >= end) {
        return Err(Failure::Timeout);
    }
    if identity["sub"].as_str() != Some(account.google_subject.as_str())
        || identity["email"].as_str() != Some(account.label.as_str())
        || identity["email_verified"].as_bool() != Some(true)
    {
        return Err(Failure::Disconnected);
    }
    Ok(access)
}

pub(crate) async fn correspondence_token<V: Vault>(
    account: &GmailAccount,
    vault: &V,
    client: &Client,
    deadline: Instant,
    check: &(dyn Fn() -> Result<()> + Sync),
) -> Result<Zeroizing<String>> {
    checked_access_token(account, vault, client, &GOOGLE, Some(deadline), Some(check)).await
}

/// Verify the selected account before the session owner takes a durable claim.
/// The returned identity and credentials stay inside the native connector.
pub async fn verify_account<V: Vault>(account: &GmailAccount, vault: &V) -> Result<()> {
    let client = client()?;
    access_token(account, vault, &client, &GOOGLE)
        .await
        .map(|_| ())
}

/// Sends only an attempt already durably claimed by the session owner. Any
/// failure after dispatch may have occurred is uncertain and is never retried.
pub async fn send_claimed<V: Vault>(
    account: &GmailAccount,
    message: &ClaimedEmail,
    vault: &V,
) -> DeliveryOutcome {
    send_with(account, message, vault, &GOOGLE).await
}

pub(crate) async fn send_with<V: Vault>(
    account: &GmailAccount,
    message: &ClaimedEmail,
    vault: &V,
    endpoints: &Endpoints<'_>,
) -> DeliveryOutcome {
    let Ok(raw) = mime(account, message) else {
        return DeliveryOutcome::NotSent;
    };
    let Ok(client) = client() else {
        return DeliveryOutcome::NotSent;
    };
    let Ok(token) = access_token(account, vault, &client, endpoints).await else {
        return DeliveryOutcome::NotSent;
    };
    let Ok(mut authorization) = header::HeaderValue::from_str(&format!("Bearer {}", &*token))
    else {
        return DeliveryOutcome::NotSent;
    };
    authorization.set_sensitive(true);
    let request = client
        .post(endpoints.send)
        .header(header::AUTHORIZATION, authorization)
        .json(&serde_json::json!({"raw": URL_SAFE_NO_PAD.encode(&*raw)}));
    if message
        .expires_at
        .is_some_and(|deadline| SystemTime::now() >= deadline)
    {
        return DeliveryOutcome::NotSent;
    }
    let Ok(response) = request.send().await else {
        return DeliveryOutcome::Uncertain;
    };
    let Ok(reply) = bounded(response).await else {
        return DeliveryOutcome::Uncertain;
    };
    match reply["id"].as_str().filter(|v| valid_header(v, 256)) {
        Some(value) => DeliveryOutcome::Sent {
            provider_ref: value.to_owned(),
        },
        None => DeliveryOutcome::Uncertain,
    }
}

/// The send-only grant cannot search the mailbox. An empty lookup is never
/// evidence of non-delivery and does not permit a second send.
pub fn reconcile_without_mail_read() -> DeliveryOutcome {
    DeliveryOutcome::Uncertain
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
        time::Instant,
    };

    struct FakeVault;
    impl Vault for FakeVault {
        fn put(&self, _: &SecretRef, _: &[u8]) -> Result<()> {
            unreachable!()
        }
        fn get(&self, _: &SecretRef) -> Result<Zeroizing<Vec<u8>>> {
            Ok(Zeroizing::new(b"synthetic-refresh".to_vec()))
        }
        fn remove(&self, _: &SecretRef) -> Result<()> {
            unreachable!()
        }
    }

    struct RemovalVault(Mutex<Vec<String>>);
    impl Vault for RemovalVault {
        fn put(&self, _: &SecretRef, _: &[u8]) -> Result<()> {
            unreachable!()
        }
        fn get(&self, _: &SecretRef) -> Result<Zeroizing<Vec<u8>>> {
            unreachable!()
        }
        fn remove(&self, id: &SecretRef) -> Result<()> {
            self.0.lock().unwrap().push(id.id());
            Ok(())
        }
    }

    #[test]
    fn disconnect_removes_both_owned_google_secrets() {
        let (mut account, _) = account_and_message();
        account.client_secret = Some(SecretRef::fresh());
        let vault = RemovalVault(Mutex::new(Vec::new()));
        assert!(remove_owned_secrets(&vault, &account));
        assert_eq!(
            *vault.0.lock().unwrap(),
            vec![
                account.refresh_token.id(),
                account.client_secret.unwrap().id()
            ]
        );
    }

    fn account_and_message() -> (GmailAccount, ClaimedEmail) {
        let account = GmailAccount {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            google_subject: "synthetic-subject".into(),
            label: "owner@example.org".into(),
            client_id: "synthetic.apps.googleusercontent.com".into(),
            client_secret: None,
            refresh_token: SecretRef::fresh(),
        };
        let message = ClaimedEmail {
            account_id: account.id,
            account_generation: account.generation,
            attempt_id: Uuid::new_v4(),
            message_id: "<synthetic@example.org>".into(),
            recipient: "recipient@example.org".into(),
            subject: "Synthetic subject".into(),
            body: "Synthetic body".into(),
            attachments: vec![],
            expires_at: None,
        };
        (account, message)
    }

    fn server(
        identity_mismatch: bool,
        drop_send: bool,
        stop_after_identity: bool,
    ) -> (String, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let paths = Arc::new(Mutex::new(Vec::new()));
        let observed = paths.clone();
        let handle = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                let (mut stream, _) = match listener.accept() {
                    Ok(value) => value,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    }
                    Err(error) => panic!("{error}"),
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut data = Vec::new();
                let mut buf = [0u8; 4096];
                let (header_end, length) = loop {
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    data.extend_from_slice(&buf[..n]);
                    if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        let end = pos + 4;
                        let headers = String::from_utf8_lossy(&data[..end]);
                        let len = headers
                            .lines()
                            .find_map(|line| {
                                line.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        break (end, len);
                    }
                };
                while data.len() < header_end + length {
                    let n = stream.read(&mut buf).unwrap();
                    assert!(n > 0);
                    data.extend_from_slice(&buf[..n]);
                }
                let request = String::from_utf8_lossy(&data[..header_end]);
                let path = request
                    .lines()
                    .next()
                    .unwrap()
                    .split_whitespace()
                    .nth(1)
                    .unwrap()
                    .to_string();
                observed.lock().unwrap().push(path.clone());
                let body = match path.as_str() {
                    "/token" => r#"{"access_token":"synthetic-access"}"#,
                    "/userinfo" if identity_mismatch => {
                        r#"{"sub":"different","email":"owner@example.org","email_verified":true}"#
                    }
                    "/userinfo" => {
                        r#"{"sub":"synthetic-subject","email":"owner@example.org","email_verified":true}"#
                    }
                    "/send" => {
                        let json: Value =
                            serde_json::from_slice(&data[header_end..header_end + length]).unwrap();
                        let raw = URL_SAFE_NO_PAD
                            .decode(json["raw"].as_str().unwrap())
                            .unwrap();
                        let text = String::from_utf8(raw).unwrap();
                        assert!(text.starts_with("From: owner@example.org\r\nDate: "));
                        assert!(text.contains("To: recipient@example.org\r\n"));
                        assert!(text.contains("Message-ID: <synthetic@example.org>\r\n"));
                        let formats = [
                            (
                                "reviewed.pdf",
                                "application/pdf",
                                b"%PDF-1.7\nSynthetic CV".as_slice(),
                            ),
                            (
                                "reviewed.docx",
                                "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
                                b"synthetic Word bytes".as_slice(),
                            ),
                        ];
                        assert_eq!(
                            text.matches("Content-Disposition: attachment").count(),
                            formats.len()
                        );
                        for (name, mime, bytes) in formats {
                            assert!(text.contains(&format!(
                                "Content-Type: {mime}\r\nContent-Disposition: attachment; filename=\"{name}\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{}",
                                lines(bytes)
                            )));
                        }
                        if drop_send {
                            break;
                        }
                        r#"{"id":"synthetic-provider-id"}"#
                    }
                    _ => panic!("unexpected path"),
                };
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
                if path == "/send"
                    || (path == "/userinfo" && (identity_mismatch || stop_after_identity))
                {
                    break;
                }
            }
        });
        (base, paths, handle)
    }

    #[test]
    fn recipient_and_message_id_reject_header_injection() {
        assert!(valid_recipient("person@example.org"));
        assert!(valid_message_id("<attempt@example.org>"));
        for value in [
            "x@example.org\r\nBcc: other@example.org",
            "a@@example.org",
            "a@example.org\n",
        ] {
            assert!(!valid_recipient(value));
        }
    }

    #[tokio::test]
    async fn claimed_send_uses_same_identity_once_and_loss_is_uncertain() {
        for lost in [false, true] {
            let (base, observed, handle) = server(false, lost, false);
            let token = format!("{base}/token");
            let userinfo = format!("{base}/userinfo");
            let send = format!("{base}/send");
            let endpoints = Endpoints {
                token: &token,
                userinfo: &userinfo,
                send: &send,
            };
            let (account, mut message) = account_and_message();
            message.attachments = vec![
                Attachment {
                    filename: "reviewed.pdf".into(),
                    content_type: "application/pdf".into(),
                    bytes: b"%PDF-1.7\nSynthetic CV".to_vec(),
                },
                Attachment {
                    filename: "reviewed.docx".into(),
                    content_type:
                        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                            .into(),
                    bytes: b"synthetic Word bytes".to_vec(),
                },
            ];
            let outcome = send_with(&account, &message, &FakeVault, &endpoints).await;
            handle.join().unwrap();
            assert_eq!(
                outcome,
                if lost {
                    DeliveryOutcome::Uncertain
                } else {
                    DeliveryOutcome::Sent {
                        provider_ref: "synthetic-provider-id".into(),
                    }
                }
            );
            assert_eq!(*observed.lock().unwrap(), ["/token", "/userinfo", "/send"]);
        }
    }

    #[tokio::test]
    async fn different_google_account_never_reaches_send() {
        let (base, observed, handle) = server(true, false, false);
        let token = format!("{base}/token");
        let userinfo = format!("{base}/userinfo");
        let send = format!("{base}/send");
        let endpoints = Endpoints {
            token: &token,
            userinfo: &userinfo,
            send: &send,
        };
        let (account, message) = account_and_message();
        assert_eq!(
            send_with(&account, &message, &FakeVault, &endpoints).await,
            DeliveryOutcome::NotSent
        );
        handle.join().unwrap();
        assert_eq!(*observed.lock().unwrap(), ["/token", "/userinfo"]);
        assert_eq!(reconcile_without_mail_read(), DeliveryOutcome::Uncertain);
    }

    #[tokio::test]
    async fn expired_mandate_is_not_dispatched_after_identity_check() {
        let (base, observed, handle) = server(false, false, true);
        let token = format!("{base}/token");
        let userinfo = format!("{base}/userinfo");
        let send = format!("{base}/send");
        let endpoints = Endpoints {
            token: &token,
            userinfo: &userinfo,
            send: &send,
        };
        let (account, mut message) = account_and_message();
        message.expires_at = Some(SystemTime::now() - Duration::from_secs(1));
        assert_eq!(
            send_with(&account, &message, &FakeVault, &endpoints).await,
            DeliveryOutcome::NotSent
        );
        handle.join().unwrap();
        assert_eq!(*observed.lock().unwrap(), ["/token", "/userinfo"]);
    }
}
