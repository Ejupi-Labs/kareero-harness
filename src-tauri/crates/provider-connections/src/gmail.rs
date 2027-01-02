use std::{
    future::Future,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime},
};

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
    connection_setup::ConnectFailure,
    file_names,
    gmail_handoff::{HandoffAuthority, HandoffRefusal, MailHandoff},
    gmail_handoff_transport::{ReadyTransport, ReleaseError},
    vault::{SecretRef, Vault},
};

const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";
const SEND_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages/send";
pub(super) const MAX_REPLY: usize = 64 * 1024;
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
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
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
    Sent {
        provider_ref: String,
    },
    NotSent,
    /// Not sent, because a connection which was needed never opened.
    NotConnected,
    Uncertain,
}

/// A coarse observation at an application-layer request boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RequestObservation {
    TokenHandoff,
    IdentityHandoff,
    SendHandoff,
    FinalExpiryRefused,
    /// A request never left, because its connection did not open.
    ConnectionNeverOpened,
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
) -> std::result::Result<RevocationOutcome, ConnectFailure> {
    revoke_at(store, id, generation, vault, REVOKE).await
}

pub(crate) const REVOKE: &str = "https://oauth2.googleapis.com/revoke";

pub(crate) async fn revoke_at<V: Vault>(
    store: &mut ProviderStore,
    id: Uuid,
    generation: Uuid,
    vault: &V,
    endpoint: &str,
) -> std::result::Result<RevocationOutcome, ConnectFailure> {
    // The store holds the token which revokes. When it does not give it out,
    // nothing is changed.
    let refresh = store.resolve_gmail(id, generation)?.refresh_token;
    vault.unlock()?;
    let secret = match vault.get(&refresh) {
        Ok(secret) => Some(secret),
        Err(Failure::NotConfigured) => None,
        Err(_) => return Err(ConnectFailure::StoreLocked),
    };
    let account = store.begin_google_revocation(id, generation)?;
    let mut confirmed = false;
    if let (Some(secret), Ok(client)) = (secret, client())
        && let Ok(token) = std::str::from_utf8(&secret)
        && let Ok(response) = client.post(endpoint).form(&[("token", token)]).send().await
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

// Not `async`: a further layer of futures overflows the stack of a debug build.
pub(crate) fn bounded(response: reqwest::Response) -> impl Future<Output = Result<Value>> {
    reply(response, false)
}

/// A successful reply within the size limit. With `token`, Google's refusal of a
/// token request is read too: a permission or client which it no longer honours
/// is `Refused`, and every other failure says nothing about the sign-in.
async fn reply(mut response: reqwest::Response, token: bool) -> Result<Value> {
    let refused = token && matches!(response.status().as_u16(), 400 | 401);
    if !response.status().is_success() && !refused {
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
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| Failure::Unavailable)?;
    if !refused {
        return Ok(value);
    }
    Err(match value["error"].as_str() {
        Some(
            "invalid_grant"
            | "invalid_client"
            | "deleted_client"
            | "disabled_client"
            | "unauthorized_client",
        ) => Failure::Refused,
        _ => Failure::Unavailable,
    })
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
            || !sendable_name(name)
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

/// A name of plain ASCII keeps the rule it always had. Any other name has to
/// follow the rule for a chosen name.
fn sendable_name(name: &str) -> bool {
    if name.is_ascii() {
        valid_header(name, 128) && !name.bytes().any(|b| b"\\/\";".contains(&b))
    } else {
        file_names::allowed(name)
    }
}

/// The type and the name of one attached file. A name which is not plain ASCII
/// stands in the extended form of RFC 2231. Its fallback is kept out of the
/// same header, where a reader which takes the first of the two would show it.
fn attachment_headers(content_type: &str, name: &str) -> String {
    if name.is_ascii() {
        return format!(
            "Content-Type: {content_type}\r\nContent-Disposition: attachment; filename=\"{name}\"\r\n"
        );
    }
    let mut escaped = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&byte) {
            escaped.push(char::from(byte));
        } else {
            escaped.push_str(&format!("%{byte:02X}"));
        }
    }
    format!(
        "Content-Type: {content_type};\r\n name=\"{}\"\r\nContent-Disposition: attachment;\r\n filename*=UTF-8''{escaped}\r\n",
        plain_name(name)
    )
}

/// What a reader shows when it cannot read the extended form. `%` and `=` are
/// left out, since some readers decode what follows them.
fn plain_name(name: &str) -> String {
    let (stem, ending) = name.split_at(name.rfind('.').unwrap_or(name.len()));
    let mut plain = String::new();
    let mut dropped = false;
    for character in stem.chars() {
        if character == ' ' || (character.is_ascii_graphic() && !"%=\"\\".contains(character)) {
            plain.push(character);
            dropped = false;
        } else if !dropped {
            plain.push('_');
            dropped = true;
        }
    }
    if !plain.chars().any(|c| c.is_ascii_alphanumeric()) {
        plain = "attachment".into();
    }
    // The store holds no file whose ending is other than its format.
    if ending.is_ascii() {
        plain.push_str(ending);
    }
    plain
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
        raw.push_str(&format!(
            "--{boundary}\r\n{}Content-Transfer-Encoding: base64\r\n\r\n{}",
            attachment_headers(&a.content_type, &a.filename),
            lines(&a.bytes)
        ));
    }
    raw.push_str(&format!("--{boundary}--\r\n"));
    Ok(Zeroizing::new(raw.as_bytes().to_vec()))
}

#[cfg(feature = "campaign-network-fixture")]
pub(crate) async fn access_token<V: Vault>(
    account: &GmailAccount,
    vault: &V,
    client: &Client,
    endpoints: &Endpoints<'_>,
) -> Result<Zeroizing<String>> {
    checked_access_token(account, vault, client, endpoints, None, None, &|_| {}).await
}

async fn refresh_access_token<V: Vault>(
    account: &GmailAccount,
    vault: &V,
    client: &Client,
    endpoints: &Endpoints<'_>,
    deadline: Option<Instant>,
    check: Option<&(dyn Fn() -> Result<()> + Sync)>,
    observe: &(dyn Fn(RequestObservation) + Sync),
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
    let token_request = client.post(endpoints.token).form(&form);
    observe(RequestObservation::TokenHandoff);
    let token = reply(send_request(token_request, observe).await?, true).await?;
    let access = token["access_token"]
        .as_str()
        .filter(|v| valid_header(v, 8192))
        .ok_or(Failure::Unavailable)?;
    Ok(Zeroizing::new(access.to_owned()))
}

/// Send one request, and report a connection which never opened.
async fn send_request(
    request: reqwest::RequestBuilder,
    observe: &(dyn Fn(RequestObservation) + Sync),
) -> Result<reqwest::Response> {
    request.send().await.map_err(|error| {
        if error.is_connect() {
            observe(RequestObservation::ConnectionNeverOpened);
        }
        Failure::Unavailable
    })
}

fn authorize_header(access: &str) -> Result<header::HeaderValue> {
    let mut authorization = header::HeaderValue::from_str(&format!("Bearer {access}"))
        .map_err(|_| Failure::Unavailable)?;
    authorization.set_sensitive(true);
    Ok(authorization)
}

fn verify_sender_identity(account: &GmailAccount, identity: &Value) -> Result<()> {
    if identity["sub"].as_str() != Some(account.google_subject.as_str())
        || identity["email"].as_str() != Some(account.label.as_str())
        || identity["email_verified"].as_bool() != Some(true)
    {
        return Err(Failure::Disconnected);
    }
    Ok(())
}

async fn checked_access_token<V: Vault>(
    account: &GmailAccount,
    vault: &V,
    client: &Client,
    endpoints: &Endpoints<'_>,
    deadline: Option<Instant>,
    check: Option<&(dyn Fn() -> Result<()> + Sync)>,
    observe: &(dyn Fn(RequestObservation) + Sync),
) -> Result<Zeroizing<String>> {
    let access =
        refresh_access_token(account, vault, client, endpoints, deadline, check, observe).await?;
    let authorization = authorize_header(&access)?;
    if let Some(check) = check {
        check()?;
    }
    if deadline.is_some_and(|end| Instant::now() >= end) {
        return Err(Failure::Timeout);
    }
    let identity_request = client
        .get(endpoints.userinfo)
        .header(header::AUTHORIZATION, authorization);
    observe(RequestObservation::IdentityHandoff);
    let identity = bounded(send_request(identity_request, observe).await?).await?;
    if let Some(check) = check {
        check()?;
    }
    if deadline.is_some_and(|end| Instant::now() >= end) {
        return Err(Failure::Timeout);
    }
    verify_sender_identity(account, &identity)?;
    Ok(access)
}

pub(crate) async fn correspondence_token<V: Vault>(
    account: &GmailAccount,
    vault: &V,
    client: &Client,
    deadline: Instant,
    check: &(dyn Fn() -> Result<()> + Sync),
) -> Result<Zeroizing<String>> {
    checked_access_token(
        account,
        vault,
        client,
        &GOOGLE,
        Some(deadline),
        Some(check),
        &|_| {},
    )
    .await
}

/// Verify the selected account before the session owner takes a durable claim.
/// The returned identity and credentials stay inside the native connector.
pub async fn verify_account<V: Vault>(account: &GmailAccount, vault: &V) -> Result<()> {
    verify_account_observed(account, vault, &|_| {}).await
}

pub async fn verify_account_observed<V: Vault>(
    account: &GmailAccount,
    vault: &V,
    observe: &(dyn Fn(RequestObservation) + Sync),
) -> Result<()> {
    let client = client()?;
    checked_access_token(account, vault, &client, &GOOGLE, None, None, observe)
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
    send_claimed_observed(account, message, vault, &|_| {}).await
}

/// Rechecks the original SQLite-owned handles while their guards are held.
pub type MailCustodyWitness<'a> = dyn Fn() -> std::result::Result<(), HandoffRefusal> + 'a;

/// A synchronous fence over the original claimed attempt and its exact
/// account generation. The callback uses the witness during the first write.
pub trait ClaimedMailAuthority: Sync {
    fn with_current<T>(
        &self,
        use_authority: impl FnOnce(&MailCustodyWitness<'_>) -> T,
    ) -> std::result::Result<T, HandoffRefusal>;
}

#[derive(Debug, Eq, PartialEq)]
pub enum GuardedDeliveryOutcome {
    Delivery(DeliveryOutcome),
    HandoffRefused(HandoffRefusal),
    ExpiredBeforeHandoff(crate::gmail_handoff::BeforeHandoffExpiry),
    ClassificationTimedOut,
    OuterTimedOut,
}

#[derive(Default)]
pub(crate) struct GuardedMailObservations {
    pub(crate) identity_accepted_at: Option<SystemTime>,
    pub(crate) message_accepted_at: Option<SystemTime>,
}

fn refused_handoff(
    reason: HandoffRefusal,
    gate: &MailHandoff,
    authority: &impl ClaimedMailAuthority,
) -> GuardedDeliveryOutcome {
    if reason != HandoffRefusal::Expired {
        return GuardedDeliveryOutcome::HandoffRefused(reason);
    }
    let evidence = authority
        .with_current(|verify| {
            verify()?;
            gate.observe_before_handoff_expiry()
        })
        .and_then(|result| result);
    match evidence {
        Ok(expiry) => GuardedDeliveryOutcome::ExpiredBeforeHandoff(expiry),
        Err(reason) => GuardedDeliveryOutcome::HandoffRefused(reason),
    }
}

pub async fn send_claimed_with_handoff<V: Vault>(
    account: &GmailAccount,
    message: &ClaimedEmail,
    vault: &V,
    gate: MailHandoff,
    authority: &impl ClaimedMailAuthority,
) -> GuardedDeliveryOutcome {
    send_with_handoff_at(
        account,
        message,
        vault,
        &GOOGLE,
        gate,
        authority,
        &mut GuardedMailObservations::default(),
    )
    .await
}

pub(crate) async fn send_with_handoff_at<V: Vault>(
    account: &GmailAccount,
    message: &ClaimedEmail,
    vault: &V,
    endpoints: &Endpoints<'_>,
    gate: MailHandoff,
    authority: &impl ClaimedMailAuthority,
    observations: &mut GuardedMailObservations,
) -> GuardedDeliveryOutcome {
    tokio::time::timeout(
        Duration::from_secs(30),
        send_guarded(
            account,
            message,
            vault,
            endpoints,
            gate,
            authority,
            observations,
        ),
    )
    .await
    .unwrap_or(GuardedDeliveryOutcome::OuterTimedOut)
}

async fn send_guarded<V: Vault>(
    account: &GmailAccount,
    message: &ClaimedEmail,
    vault: &V,
    endpoints: &Endpoints<'_>,
    mut gate: MailHandoff,
    authority: &impl ClaimedMailAuthority,
    observations: &mut GuardedMailObservations,
) -> GuardedDeliveryOutcome {
    use GuardedDeliveryOutcome::*;
    if let Err(reason) = gate.assert_claim(message.attempt_id, message.expires_at) {
        return HandoffRefused(reason);
    }
    if let Err(reason) = authority
        .with_current(|verify| verify().and_then(|()| gate.check_before_connect()))
        .and_then(|result| result)
    {
        return refused_handoff(reason, &gate, authority);
    }
    let (Ok(raw), Ok(client)) = (mime(account, message), client()) else {
        return Delivery(DeliveryOutcome::NotSent);
    };
    let opened = AtomicBool::new(true);
    let watch = |seen: RequestObservation| note_unopened(&opened, seen);
    let Ok(token) =
        refresh_access_token(account, vault, &client, endpoints, None, None, &watch).await
    else {
        return Delivery(not_sent(&opened));
    };
    let Ok(authorization) = authorize_header(&token) else {
        return Delivery(DeliveryOutcome::NotSent);
    };

    let identity_transport = match ReadyTransport::connect(
        reqwest::Method::GET,
        endpoints.userinfo,
        authorization.clone(),
        Vec::new(),
    )
    .await
    {
        Ok(connected) => connected,
        // Nothing is queued before a connection is ready: no message left.
        Err(_) => return Delivery(DeliveryOutcome::NotConnected),
    };
    let identity = match (identity_transport.stage(), gate.for_release()) {
        (Ok(staged), Ok(cutoff)) => match staged.release(cutoff, authority).await {
            Ok(active) => active,
            Err(ReleaseError::PossiblyReleased) => return ClassificationTimedOut,
            Err(ReleaseError::Refused(HandoffRefusal::Expired)) => {
                return HandoffRefused(HandoffRefusal::IdentityWindowNotEntered);
            }
            Err(ReleaseError::Refused(reason)) => return HandoffRefused(reason),
        },
        (_, Err(reason)) => return HandoffRefused(reason),
        (Err(_), _) => return HandoffRefused(HandoffRefusal::TransportUnavailable),
    };
    observations.identity_accepted_at = Some(identity.accepted_at.wall_time());
    let classification = match gate.begin_identity_at(identity.accepted_at) {
        Ok(Some(entered)) => entered,
        _ => return ClassificationTimedOut,
    };
    let identity =
        match tokio::time::timeout_at(classification.deadline().into(), identity.finish()).await {
            Ok(Ok(reply)) if classification.can_classify(message.attempt_id, Instant::now()) => {
                reply
            }
            Ok(Ok(_)) | Err(_) => return ClassificationTimedOut,
            Ok(Err(_)) => return Delivery(DeliveryOutcome::NotSent),
        };
    if verify_sender_identity(account, &identity).is_err() {
        return Delivery(DeliveryOutcome::NotSent);
    }
    if let Err(reason) = authority
        .with_current(|verify| verify().and_then(|()| gate.check_before_connect()))
        .and_then(|result| result)
    {
        return refused_handoff(reason, &gate, authority);
    }
    let Ok(body) = serde_json::to_vec(&serde_json::json!({"raw": URL_SAFE_NO_PAD.encode(&*raw)}))
    else {
        return Delivery(DeliveryOutcome::NotSent);
    };
    let transport =
        match ReadyTransport::connect(reqwest::Method::POST, endpoints.send, authorization, body)
            .await
        {
            Ok(connected) => connected,
            Err(_) => return Delivery(DeliveryOutcome::NotConnected),
        };
    let active = match (transport.stage(), gate.for_release()) {
        (Ok(staged), Ok(cutoff)) => match staged.release(cutoff, authority).await {
            Ok(active) => active,
            Err(ReleaseError::PossiblyReleased) => return Delivery(DeliveryOutcome::Uncertain),
            Err(ReleaseError::Refused(reason)) => return refused_handoff(reason, &gate, authority),
        },
        (_, Err(reason)) => return HandoffRefused(reason),
        (Err(_), _) => return HandoffRefused(HandoffRefusal::TransportUnavailable),
    };
    observations.message_accepted_at = Some(active.accepted_at.wall_time());
    if gate
        .accept_at(
            message.attempt_id,
            HandoffAuthority::Current,
            active.accepted_at,
            || (),
        )
        .is_err()
    {
        return Delivery(DeliveryOutcome::Uncertain);
    }
    let response = active.finish();
    let Ok(reply) = response.await else {
        return Delivery(DeliveryOutcome::Uncertain);
    };
    match reply["id"].as_str().filter(|v| valid_header(v, 256)) {
        Some(value) => Delivery(DeliveryOutcome::Sent {
            provider_ref: value.to_owned(),
        }),
        None => Delivery(DeliveryOutcome::Uncertain),
    }
}

pub async fn send_claimed_observed<V: Vault>(
    account: &GmailAccount,
    message: &ClaimedEmail,
    vault: &V,
    observe: &(dyn Fn(RequestObservation) + Sync),
) -> DeliveryOutcome {
    send_with_observer(account, message, vault, &GOOGLE, observe).await
}

#[cfg(any(test, feature = "campaign-network-fixture"))]
pub(crate) async fn send_with<V: Vault>(
    account: &GmailAccount,
    message: &ClaimedEmail,
    vault: &V,
    endpoints: &Endpoints<'_>,
) -> DeliveryOutcome {
    send_with_observer(account, message, vault, endpoints, &|_| {}).await
}

fn note_unopened(opened: &AtomicBool, seen: RequestObservation) {
    if seen == RequestObservation::ConnectionNeverOpened {
        opened.store(false, Ordering::SeqCst);
    }
}

/// Why nothing was sent, after a step before the message failed.
fn not_sent(opened: &AtomicBool) -> DeliveryOutcome {
    if opened.load(Ordering::SeqCst) {
        DeliveryOutcome::NotSent
    } else {
        DeliveryOutcome::NotConnected
    }
}

async fn send_with_observer<V: Vault>(
    account: &GmailAccount,
    message: &ClaimedEmail,
    vault: &V,
    endpoints: &Endpoints<'_>,
    observe: &(dyn Fn(RequestObservation) + Sync),
) -> DeliveryOutcome {
    let Ok(raw) = mime(account, message) else {
        return DeliveryOutcome::NotSent;
    };
    let Ok(client) = client() else {
        return DeliveryOutcome::NotSent;
    };
    let opened = AtomicBool::new(true);
    let watch = |seen: RequestObservation| {
        note_unopened(&opened, seen);
        observe(seen);
    };
    let Ok(token) =
        checked_access_token(account, vault, &client, endpoints, None, None, &watch).await
    else {
        return not_sent(&opened);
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
        observe(RequestObservation::FinalExpiryRefused);
        return DeliveryOutcome::NotSent;
    }
    observe(RequestObservation::SendHandoff);
    let response = match request.send().await {
        Ok(response) => response,
        // The connection never opened, so no byte of the message left.
        Err(error) if error.is_connect() => return DeliveryOutcome::NotConnected,
        Err(_) => return DeliveryOutcome::Uncertain,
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

#[cfg(target_os = "linux")]
pub mod local_calibration;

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
        token_unusable: bool,
    ) -> (String, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
        server_with_identity_hold(
            identity_mismatch,
            drop_send,
            stop_after_identity,
            token_unusable,
            None,
        )
    }

    fn server_with_identity_hold(
        identity_mismatch: bool,
        drop_send: bool,
        stop_after_identity: bool,
        token_unusable: bool,
        identity_reply_after: Option<Instant>,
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
                    "/token" if token_unusable => r#"{}"#,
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
                if path == "/userinfo"
                    && let Some(reply_after) = identity_reply_after
                {
                    thread::sleep(reply_after.saturating_duration_since(Instant::now()));
                }
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
                if path == "/send"
                    || (path == "/token" && token_unusable)
                    || (path == "/userinfo" && (identity_mismatch || stop_after_identity))
                {
                    break;
                }
            }
        });
        (base, paths, handle)
    }

    fn attached(name: &str) -> Result<String> {
        let (account, mut message) = account_and_message();
        message.attachments = vec![Attachment {
            filename: name.into(),
            content_type: "application/pdf".into(),
            bytes: b"%PDF-1.7\n".to_vec(),
        }];
        let raw = mime(&account, &message)?;
        Ok(String::from_utf8(raw.to_vec()).unwrap())
    }

    /// The name of a `filename*` parameter, read back by the rule of RFC 2231.
    fn read_back(message: &str) -> String {
        let value = message
            .split_once("\r\n filename*=UTF-8''")
            .and_then(|(_, rest)| rest.split_once("\r\n"))
            .unwrap()
            .0;
        let mut bytes = Vec::new();
        let mut rest = value.bytes();
        while let Some(byte) = rest.next() {
            if byte == b'%' {
                let pair = [rest.next().unwrap(), rest.next().unwrap()];
                bytes.push(u8::from_str_radix(std::str::from_utf8(&pair).unwrap(), 16).unwrap());
            } else {
                bytes.push(byte);
            }
        }
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn a_plain_name_is_written_as_before() {
        for name in [
            "reviewed.pdf",
            "Jane Doe (final) 100% <v2>? a=b.pdf",
            &format!("{}.pdf", "a".repeat(124)),
        ] {
            assert!(attached(name).unwrap().contains(&format!(
                "\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"{name}\"\r\nContent-Transfer-Encoding: base64\r\n"
            )));
        }
    }

    #[test]
    fn a_name_in_another_script_goes_whole_with_a_plain_fallback() {
        let longest = [
            format!("Z\u{e9}{}.pdf", "a".repeat(114)),
            format!("{}.pdf", "\u{628}".repeat(116)),
            format!("{}.pdf", "\u{5c71}".repeat(83)),
        ];
        for name in longest.iter().map(String::as_str).chain([
            "Curr\u{ed}culo 100% 'final' (1).pdf",
            "\u{645}\u{631}\u{6cc}\u{645}-CV.pdf",
        ]) {
            let message = attached(name).unwrap();
            assert_eq!(read_back(&message), name);
            assert!(!message.contains("filename=\""));
            assert!(message.is_ascii());
            assert!(message.split("\r\n").all(|line| line.len() <= 998));
        }
        for (name, fallback) in [
            ("Curr\u{ed}culo 100% final.pdf", "Curr_culo 100_ final.pdf"),
            ("\u{645}\u{631}\u{6cc}\u{645}-CV.pdf", "_-CV.pdf"),
            ("\u{5c71}\u{7530}.pdf", "attachment.pdf"),
        ] {
            assert!(attached(name).unwrap().contains(&format!(
                "Content-Type: application/pdf;\r\n name=\"{fallback}\"\r\n"
            )));
        }
    }

    #[test]
    fn a_name_which_could_not_arrive_as_written_is_refused() {
        for name in [
            "a\".pdf",
            "a;b.pdf",
            "a\r\nBcc: other@example.org.pdf",
            "a\\b.pdf",
            "a/b.pdf",
            "\u{e9}\".pdf",
            "\u{e9};.pdf",
            "\u{e9}\n.pdf",
            "\u{e9}\u{2028}.pdf",
            "cv\u{202e}fdp.pdf",
            "\u{e9}:.pdf",
        ] {
            assert!(
                matches!(attached(name), Err(Failure::InvalidInput)),
                "{name:?}"
            );
            assert!(!supports_attachments(
                0,
                std::iter::once((name, "application/pdf", 1))
            ));
        }
        assert!(attached(&format!("{}.pdf", "a".repeat(125))).is_err());
        assert!(attached(&format!("{}.pdf", "\u{5c71}".repeat(84))).is_err());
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
            let (base, observed, handle) = server(false, lost, false, false);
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
            let handoffs = Mutex::new(Vec::new());
            let outcome = send_with_observer(&account, &message, &FakeVault, &endpoints, &|kind| {
                handoffs.lock().unwrap().push(kind)
            })
            .await;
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
            assert_eq!(
                *handoffs.lock().unwrap(),
                [
                    RequestObservation::TokenHandoff,
                    RequestObservation::IdentityHandoff,
                    RequestObservation::SendHandoff
                ]
            );
        }
    }

    struct CurrentClaim;

    impl ClaimedMailAuthority for CurrentClaim {
        fn with_current<T>(
            &self,
            use_authority: impl FnOnce(&MailCustodyWitness<'_>) -> T,
        ) -> std::result::Result<T, HandoffRefusal> {
            Ok(use_authority(&|| Ok(())))
        }
    }

    #[tokio::test]
    async fn identity_actually_sent_before_expiry_can_be_classified_after_it_without_send() {
        let cutoff = SystemTime::now() + Duration::from_millis(850);
        let reply_after = Instant::now() + Duration::from_millis(930);
        let (base, observed, handle) =
            server_with_identity_hold(false, false, true, false, Some(reply_after));
        let endpoints = Endpoints {
            token: &format!("{base}/token"),
            userinfo: &format!("{base}/userinfo"),
            send: &format!("{base}/send"),
        };
        let (account, mut message) = account_and_message();
        message.expires_at = Some(cutoff);
        let gate = MailHandoff::new(
            message.attempt_id,
            Some(cutoff),
            crate::gmail_handoff::HandoffClock::sample(),
        );
        let outcome = send_guarded(
            &account,
            &message,
            &FakeVault,
            &endpoints,
            gate,
            &CurrentClaim,
            &mut GuardedMailObservations::default(),
        )
        .await;
        handle.join().unwrap();
        let GuardedDeliveryOutcome::ExpiredBeforeHandoff(proof) = outcome else {
            panic!("expected a joined expiry proof, got {outcome:?}");
        };
        assert_eq!(proof.attempt(), message.attempt_id);
        assert_eq!(proof.cutoff(), cutoff);
        assert!(proof.sampled_at() >= cutoff);
        assert_eq!(*observed.lock().unwrap(), ["/token", "/userinfo"]);
    }

    #[tokio::test]
    async fn guarded_gmail_accepts_once_on_the_ready_connection_and_preserves_a_lost_reply() {
        for drop_send in [false, true] {
            let (base, observed, handle) = server(false, drop_send, false, false);
            let endpoints = Endpoints {
                token: &format!("{base}/token"),
                userinfo: &format!("{base}/userinfo"),
                send: &format!("{base}/send"),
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
            message.expires_at = Some(SystemTime::now() + Duration::from_secs(10));
            let gate = MailHandoff::new(
                message.attempt_id,
                message.expires_at,
                crate::gmail_handoff::HandoffClock::sample(),
            );
            let outcome = send_guarded(
                &account,
                &message,
                &FakeVault,
                &endpoints,
                gate,
                &CurrentClaim,
                &mut GuardedMailObservations::default(),
            )
            .await;
            handle.join().unwrap();
            let expected = if drop_send {
                DeliveryOutcome::Uncertain
            } else {
                DeliveryOutcome::Sent {
                    provider_ref: "synthetic-provider-id".into(),
                }
            };
            assert_eq!(outcome, GuardedDeliveryOutcome::Delivery(expected));
            assert_eq!(*observed.lock().unwrap(), ["/token", "/userinfo", "/send"]);
        }
    }

    /// An address on this computer at which nothing listens.
    fn closed_address() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    }

    #[tokio::test]
    async fn a_connection_which_never_opened_is_not_sent() {
        for guarded in [false, true] {
            let (base, observed, handle) = server(false, false, true, false);
            let token = format!("{base}/token");
            let userinfo = format!("{base}/userinfo");
            let send = format!("{}/send", closed_address());
            let endpoints = Endpoints {
                token: &token,
                userinfo: &userinfo,
                send: &send,
            };
            let (account, mut message) = account_and_message();
            if guarded {
                message.expires_at = Some(SystemTime::now() + Duration::from_secs(20));
                let gate = MailHandoff::new(
                    message.attempt_id,
                    message.expires_at,
                    crate::gmail_handoff::HandoffClock::sample(),
                );
                let outcome = send_guarded(
                    &account,
                    &message,
                    &FakeVault,
                    &endpoints,
                    gate,
                    &CurrentClaim,
                    &mut GuardedMailObservations::default(),
                )
                .await;
                assert_eq!(
                    outcome,
                    GuardedDeliveryOutcome::Delivery(DeliveryOutcome::NotConnected)
                );
            } else {
                assert_eq!(
                    send_with(&account, &message, &FakeVault, &endpoints).await,
                    DeliveryOutcome::NotConnected
                );
            }
            handle.join().unwrap();
            assert_eq!(*observed.lock().unwrap(), ["/token", "/userinfo"]);
        }
    }

    /// Only a reply which ends the permission or the client refuses the sign-in.
    #[tokio::test]
    async fn a_refused_sign_in_differs_from_an_unanswered_one() {
        for (status, reply, expected) in [
            (
                "400 Bad Request",
                r#"{"error":"invalid_grant"}"#,
                Failure::Refused,
            ),
            (
                "401 Unauthorized",
                r#"{"error":"invalid_client"}"#,
                Failure::Refused,
            ),
            (
                "400 Bad Request",
                r#"{"error":"invalid_request"}"#,
                Failure::Unavailable,
            ),
            ("400 Bad Request", "not a reply", Failure::Unavailable),
            (
                "500 Internal Server Error",
                r#"{"error":"invalid_grant"}"#,
                Failure::Unavailable,
            ),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let token = format!("http://{}/token", listener.local_addr().unwrap());
            let handle = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = Vec::new();
                let mut buffer = [0u8; 4096];
                // The form ends with the grant type.
                while !request.ends_with(b"grant_type=refresh_token") {
                    let read = stream.read(&mut buffer).unwrap();
                    assert!(read > 0);
                    request.extend_from_slice(&buffer[..read]);
                }
                write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{reply}", reply.len()).unwrap();
            });
            let endpoints = Endpoints {
                token: &token,
                userinfo: &token,
                send: &token,
            };
            let (account, _) = account_and_message();
            let outcome = checked_access_token(
                &account,
                &FakeVault,
                &client().unwrap(),
                &endpoints,
                None,
                None,
                &|_| {},
            )
            .await;
            assert_eq!(outcome.err(), Some(expected), "{status}");
            handle.join().unwrap();
        }
    }

    /// The sign-in of the account is confirmed before the message. A connection
    /// for that which never opens is reported in the same way.
    #[tokio::test]
    async fn a_sign_in_which_cannot_be_reached_is_not_connected() {
        let closed = closed_address();
        let token = format!("{closed}/token");
        let userinfo = format!("{closed}/userinfo");
        let send = format!("{closed}/send");
        let endpoints = Endpoints {
            token: &token,
            userinfo: &userinfo,
            send: &send,
        };
        let (account, message) = account_and_message();
        assert_eq!(
            send_with(&account, &message, &FakeVault, &endpoints).await,
            DeliveryOutcome::NotConnected
        );
    }

    #[tokio::test]
    async fn different_google_account_never_reaches_send() {
        let (base, observed, handle) = server(true, false, false, false);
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
        let (base, observed, handle) = server(false, false, true, false);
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
        let handoffs = Mutex::new(Vec::new());
        let outcome = send_with_observer(&account, &message, &FakeVault, &endpoints, &|kind| {
            handoffs.lock().unwrap().push(kind)
        })
        .await;
        assert_eq!(outcome, DeliveryOutcome::NotSent);
        handle.join().unwrap();
        assert_eq!(*observed.lock().unwrap(), ["/token", "/userinfo"]);
        assert_eq!(
            *handoffs.lock().unwrap(),
            [
                RequestObservation::TokenHandoff,
                RequestObservation::IdentityHandoff,
                RequestObservation::FinalExpiryRefused,
            ]
        );
    }

    #[tokio::test]
    async fn validation_and_unusable_token_stop_before_distinct_request_boundaries() {
        let (base, observed, handle) = server(false, false, false, true);
        let token = format!("{base}/token");
        let userinfo = format!("{base}/userinfo");
        let send = format!("{base}/send");
        let endpoints = Endpoints {
            token: &token,
            userinfo: &userinfo,
            send: &send,
        };
        let (account, _) = account_and_message();
        let mut invalid = account.clone();
        invalid.client_id.clear();
        let client = client().unwrap();
        let handoffs = Mutex::new(Vec::new());
        let observe = |kind| handoffs.lock().unwrap().push(kind);
        let preflight = checked_access_token(
            &invalid, &FakeVault, &client, &endpoints, None, None, &observe,
        )
        .await;
        assert!(preflight.is_err());
        assert!(handoffs.lock().unwrap().is_empty());
        let reply = checked_access_token(
            &account, &FakeVault, &client, &endpoints, None, None, &observe,
        )
        .await;
        assert!(reply.is_err());
        handle.join().unwrap();
        assert_eq!(*observed.lock().unwrap(), ["/token"]);
        assert_eq!(
            *handoffs.lock().unwrap(),
            [RequestObservation::TokenHandoff]
        );
    }
}
