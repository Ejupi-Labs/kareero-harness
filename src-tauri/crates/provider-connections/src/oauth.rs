use std::{future::Future, net::Ipv4Addr, task::Poll, time::Duration};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::header;
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::{Instant, timeout_at},
};
use url::Url;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    Failure, Result,
    config::ProviderStore,
    connection_setup::{ConnectFailure, SignInStop},
    gmail::{self, GmailAccount},
    vault::{SecretRef, Vault, discard, save_new},
};

const AUTHORIZE: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const USERINFO: &str = "https://openidconnect.googleapis.com/v1/userinfo";
const GMAIL_SEND: &str = "https://www.googleapis.com/auth/gmail.send";
const GMAIL_METADATA: &str = "https://www.googleapis.com/auth/gmail.metadata";
const GMAIL_READONLY: &str = "https://www.googleapis.com/auth/gmail.readonly";
/// The time a person has for Google's consent.
pub const LIFETIME: Duration = Duration::from_secs(300);
/// How long one connection to the callback may take to send its request, so
/// that a silent one does not hold back the real answer.
const REQUEST_WAIT: Duration = Duration::from_secs(3);

/// Where a sign-in goes. Tests answer on loopback addresses in Google's place.
pub(crate) struct Google {
    pub(crate) token: String,
    pub(crate) userinfo: String,
    pub(crate) consent: Duration,
    /// Opens the consent page. False when no web browser could be started.
    pub(crate) open: Box<dyn Fn(&Url) -> bool + Send + Sync>,
}

impl Default for Google {
    fn default() -> Self {
        Self {
            token: TOKEN.to_owned(),
            userinfo: USERINFO.to_owned(),
            consent: LIFETIME,
            open: Box::new(|url| webbrowser::open(url.as_str()).is_ok()),
        }
    }
}

/// The client secret of one sign-in.
enum ClientSecret {
    /// Already saved for the account which this grant extends.
    Saved(SecretRef),
    /// Typed for this sign-in: held in memory, and saved under this reference
    /// only together with Google's token.
    Typed(SecretRef, Zeroizing<String>),
}

impl ClientSecret {
    fn reference(&self) -> &SecretRef {
        match self {
            Self::Saved(reference) | Self::Typed(reference, _) => reference,
        }
    }
}

/// User-initiated native flow. The renderer supplies the public client ID only;
/// the optional client secret and OAuth callback remain outside the webview. The
/// secret was asked for before this, outside the asynchronous runtime.
pub(crate) async fn authorize_and_save<V: Vault>(
    client_id: String,
    client_secret: Option<Zeroizing<String>>,
    vault: &V,
    store: &mut ProviderStore,
    google: &Google,
    stop: &SignInStop,
    naming: impl FnOnce(&[&SecretRef]) -> std::result::Result<(), ConnectFailure>,
) -> std::result::Result<crate::config::ConnectionStatus, ConnectFailure> {
    if !gmail::valid_client_id(&client_id) {
        return Err(Failure::InvalidInput.into());
    }
    let secret = client_secret.map(|value| ClientSecret::Typed(SecretRef::fresh(), value));
    let (pending, url) =
        PendingAuthorization::prepare_scope(client_id, secret, GMAIL_SEND, google).await?;
    if !(google.open)(&url) {
        return Err(ConnectFailure::NoBrowser);
    }
    let account = pending
        .complete(vault, SecretRef::fresh(), stop, naming)
        .await?;
    // A catalog which refuses the account must not leave what was just saved.
    let saved = store.commit_gmail_save(&account, None);
    let listed = match saved {
        Ok(true) => Some(true),
        Ok(false) => {
            store.lists_after_an_error("gmail_connections", account.id, account.generation)
        }
        Err(_) => Some(false),
    };
    match listed {
        Some(true) => (),
        Some(false) => {
            let token = discard(vault, &account.refresh_token);
            if let Some(reference) = &account.client_secret {
                discard(vault, reference)?;
            }
            token?;
            return Err(saved.err().unwrap_or(Failure::Unavailable).into());
        }
        // Both stay, as the saved connection may need them.
        None => return Err(ConnectFailure::LeftInStore),
    }
    Ok(account.public_status())
}

/// The token or identity request, with the causes a person can act on told
/// apart by the status alone. Google's text is neither shown nor logged.
async fn ask_google(
    request: reqwest::RequestBuilder,
    token: bool,
) -> std::result::Result<serde_json::Value, ConnectFailure> {
    let response = request
        .send()
        .await
        .map_err(|_| ConnectFailure::GoogleUnreachable)?;
    match response.status().as_u16() {
        400 | 401 | 403 if token => Err(ConnectFailure::ClientRefused),
        408 | 429 | 500.. => Err(ConnectFailure::GoogleUnreachable),
        _ => Ok(gmail::bounded(response).await?),
    }
}

/// Kept only in native memory; never serialize a verifier, state or callback code.
pub struct PendingAuthorization {
    listener: TcpListener,
    redirect: String,
    client_id: String,
    client_secret: Option<ClientSecret>,
    verifier: Zeroizing<String>,
    state: Zeroizing<String>,
    deadline: Instant,
    required_scope: &'static str,
    token_endpoint: String,
    identity_endpoint: String,
}

fn random_token() -> Zeroizing<String> {
    let mut bytes = Zeroizing::new(Vec::with_capacity(32));
    bytes.extend_from_slice(Uuid::new_v4().as_bytes());
    bytes.extend_from_slice(Uuid::new_v4().as_bytes());
    Zeroizing::new(URL_SAFE_NO_PAD.encode(&*bytes))
}

impl PendingAuthorization {
    async fn begin_scope(
        client_id: String,
        client_secret: Option<SecretRef>,
        required_scope: &'static str,
    ) -> Result<Self> {
        let google = Google::default();
        let client_secret = client_secret.map(ClientSecret::Saved);
        let (pending, url) =
            Self::prepare_scope(client_id, client_secret, required_scope, &google).await?;
        if !(google.open)(&url) {
            return Err(Failure::Unavailable);
        }
        Ok(pending)
    }

    pub(crate) async fn begin_metadata(
        client_id: String,
        client_secret: Option<SecretRef>,
    ) -> Result<Self> {
        Self::begin_scope(client_id, client_secret, GMAIL_METADATA).await
    }

    pub(crate) async fn begin_readonly(
        client_id: String,
        client_secret: Option<SecretRef>,
    ) -> Result<Self> {
        Self::begin_scope(client_id, client_secret, GMAIL_READONLY).await
    }

    async fn prepare_scope(
        client_id: String,
        client_secret: Option<ClientSecret>,
        required_scope: &'static str,
        google: &Google,
    ) -> Result<(Self, Url)> {
        if !gmail::valid_client_id(&client_id) {
            return Err(Failure::InvalidInput);
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| Failure::Unavailable)?;
        let port = listener
            .local_addr()
            .map_err(|_| Failure::Unavailable)?
            .port();
        let redirect = format!("http://127.0.0.1:{port}/oauth/callback");
        let verifier = random_token();
        let state = random_token();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = Url::parse(AUTHORIZE).map_err(|_| Failure::Unavailable)?;
        url.query_pairs_mut()
            .append_pair("client_id", &client_id)
            .append_pair("redirect_uri", &redirect)
            .append_pair("response_type", "code")
            .append_pair("scope", &format!("openid email {required_scope}"))
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent")
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state);
        let pending = Self {
            listener,
            redirect,
            client_id,
            client_secret,
            verifier,
            state,
            deadline: Instant::now() + google.consent,
            required_scope,
            token_endpoint: google.token.clone(),
            identity_endpoint: google.userinfo.clone(),
        };
        Ok((pending, url))
    }

    async fn callback(&self) -> Result<Zeroizing<String>> {
        // Only a connection which sends a request counts toward the limit, so
        // silent ones cannot use it up before the real answer.
        let mut requests = 0;
        while requests < 10 {
            let (mut stream, peer) = timeout_at(self.deadline, self.listener.accept())
                .await
                .map_err(|_| Failure::Timeout)?
                .map_err(|_| Failure::Unavailable)?;
            if !peer.ip().is_loopback() {
                continue;
            }
            let mut buf = [0u8; 8192];
            let mut n = 0;
            let read_by = self.deadline.min(Instant::now() + REQUEST_WAIT);
            while n < buf.len() && !buf[..n].windows(4).any(|window| window == b"\r\n\r\n") {
                match timeout_at(read_by, stream.read(&mut buf[n..])).await {
                    Ok(Ok(count)) if count > 0 => n += count,
                    _ => break,
                }
            }
            if !buf[..n].windows(4).any(|window| window == b"\r\n\r\n") {
                if Instant::now() >= self.deadline {
                    return Err(Failure::Timeout);
                }
                continue;
            }
            requests += 1;
            let request = std::str::from_utf8(&buf[..n]).unwrap_or("");
            let first = request.lines().next().unwrap_or("");
            let mut parts = first.split_whitespace();
            let valid_method = parts.next() == Some("GET");
            let target = parts.next().unwrap_or("");
            let valid_version =
                matches!(parts.next(), Some("HTTP/1.1" | "HTTP/1.0")) && parts.next().is_none();
            let parsed = Url::parse(&format!("http://127.0.0.1{target}"));
            let mut state = None;
            let mut code = None;
            let mut denied = false;
            let mut invalid = !valid_method || !valid_version;
            if let Ok(url) = parsed {
                if url.path() != "/oauth/callback" {
                    invalid = true;
                }
                for (key, value) in url.query_pairs() {
                    match key.as_ref() {
                        "state" if state.is_none() => state = Some(value.into_owned()),
                        "code" if code.is_none() => code = Some(Zeroizing::new(value.into_owned())),
                        "error" if !denied => denied = true,
                        "state" | "code" | "error" => invalid = true,
                        _ => (),
                    }
                }
            } else {
                invalid = true;
            }
            if state.as_deref() != Some(self.state.as_str()) || (denied && code.is_some()) {
                invalid = true;
            }
            if invalid || (!denied && code.is_none()) {
                continue;
            }
            let response = b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: 47\r\n\r\nReturn to Kareero. You may close this window.\r\n";
            let _ = timeout_at(self.deadline, stream.write_all(response)).await;
            if denied {
                return Err(Failure::Refused);
            }
            let code = code.ok_or(Failure::Unavailable)?;
            if code.is_empty() || code.len() > 4096 || code.chars().any(char::is_control) {
                return Err(Failure::Unavailable);
            }
            return Ok(code);
        }
        Err(Failure::Unavailable)
    }

    /// The native owner persists this reserved reference before starting OAuth.
    pub(crate) async fn finish_reserved<V: Vault>(
        self,
        vault: &V,
        reference: SecretRef,
    ) -> Result<GmailAccount> {
        Ok(self
            // The owner of the reservation has recorded the name already.
            .complete(vault, reference, &SignInStop::default(), |_| Ok(()))
            .await?)
    }

    /// Completes consent, verifies the Google identity over TLS, and stores the
    /// refresh token in the system vault. No send or mailbox read occurs here.
    async fn complete<V: Vault>(
        self,
        vault: &V,
        reference: SecretRef,
        stop: &SignInStop,
        naming: impl FnOnce(&[&SecretRef]) -> std::result::Result<(), ConnectFailure>,
    ) -> std::result::Result<GmailAccount, ConnectFailure> {
        if !reference.valid()
            || self
                .client_secret
                .as_ref()
                .is_some_and(|secret| *secret.reference() == reference)
        {
            return Err(Failure::InvalidInput.into());
        }
        let mut stopped = stop.wait();
        let answer = {
            let mut callback = std::pin::pin!(self.callback());
            std::future::poll_fn(|context| {
                if std::pin::Pin::new(&mut stopped).poll(context).is_ready() {
                    return Poll::Ready(Err(Failure::Cancelled));
                }
                callback.as_mut().poll(context)
            })
            .await
        };
        if !stop.answered() {
            return Err(ConnectFailure::Cancelled);
        }
        let code = answer?;
        let saved = match &self.client_secret {
            Some(ClientSecret::Saved(id)) => Some(vault.get(id)?),
            _ => None,
        };
        let secret = match &self.client_secret {
            Some(ClientSecret::Typed(_, value)) => Some(value.as_str()),
            _ => saved
                .as_deref()
                .map(|bytes| std::str::from_utf8(bytes.as_slice()))
                .transpose()
                .map_err(|_| Failure::VaultUnavailable)?,
        };
        let mut form = vec![
            ("client_id", self.client_id.as_str()),
            ("code", code.as_str()),
            ("code_verifier", self.verifier.as_str()),
            ("redirect_uri", self.redirect.as_str()),
            ("grant_type", "authorization_code"),
        ];
        if let Some(value) = secret {
            form.push(("client_secret", value));
        }
        let client = gmail::client()?;
        let token = ask_google(client.post(&self.token_endpoint).form(&form), true).await?;
        let scopes = token["scope"].as_str().ok_or(Failure::Unavailable)?;
        if !["openid", self.required_scope]
            .iter()
            .all(|scope| scopes.split_whitespace().any(|s| s == *scope))
            || !scopes
                .split_whitespace()
                .any(|s| s == "email" || s == "https://www.googleapis.com/auth/userinfo.email")
        {
            return Err(ConnectFailure::Refused);
        }
        if matches!(self.required_scope, GMAIL_METADATA | GMAIL_READONLY)
            && scopes.split_whitespace().any(|scope| {
                !matches!(
                    scope,
                    "openid" | "email" | "https://www.googleapis.com/auth/userinfo.email"
                ) && scope != self.required_scope
            })
        {
            return Err(ConnectFailure::Refused);
        }
        let access = Zeroizing::new(
            token["access_token"]
                .as_str()
                .filter(|v| gmail::valid_header(v, 8192))
                .ok_or(Failure::Unavailable)?
                .to_owned(),
        );
        let refresh = Zeroizing::new(
            token["refresh_token"]
                .as_str()
                .filter(|v| gmail::valid_header(v, 8192))
                .ok_or(Failure::Unavailable)?
                .to_owned(),
        );
        let mut auth = header::HeaderValue::from_str(&format!("Bearer {}", &*access))
            .map_err(|_| Failure::Unavailable)?;
        auth.set_sensitive(true);
        let identity = ask_google(
            client
                .get(&self.identity_endpoint)
                .header(header::AUTHORIZATION, auth),
            false,
        )
        .await?;
        let subject = identity["sub"]
            .as_str()
            .filter(|v| gmail::valid_header(v, 256))
            .ok_or(Failure::Unavailable)?;
        let email = identity["email"]
            .as_str()
            .filter(|v| gmail::valid_header(v, 254))
            .ok_or(Failure::Unavailable)?;
        if identity["email_verified"].as_bool() != Some(true) {
            return Err(ConnectFailure::Unavailable);
        }
        let account = GmailAccount {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            google_subject: subject.to_owned(),
            label: email.to_owned(),
            client_id: self.client_id,
            client_secret: self
                .client_secret
                .as_ref()
                .map(|secret| secret.reference().clone()),
            refresh_token: reference,
        };
        // An address which Kareero cannot read is not a refusal by Google.
        account
            .validate()
            .map_err(|_| ConnectFailure::Unavailable)?;
        // A store which does not unlock has had nothing written to it.
        vault.unlock().map_err(|_| ConnectFailure::NotStored)?;
        let mut names = vec![&account.refresh_token];
        if let Some(ClientSecret::Typed(id, _)) = &self.client_secret {
            names.push(id);
        }
        naming(&names)?;
        // The secret goes first: should the second save and the removal both
        // fail, what remains is not the permission.
        let typed = match &self.client_secret {
            Some(ClientSecret::Typed(id, value)) => {
                save_new(vault, id, value.as_bytes())?;
                Some(id)
            }
            _ => None,
        };
        if let Err(failure) = save_new(vault, &account.refresh_token, refresh.as_bytes()) {
            if let Some(id) = typed {
                discard(vault, id)?;
            }
            return Err(failure);
        }
        Ok(account)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{io::AsyncWriteExt, net::TcpStream};

    #[tokio::test]
    async fn metadata_consent_requests_a_distinct_minimal_grant() {
        let (_, url) = PendingAuthorization::prepare_scope(
            "synthetic.apps.googleusercontent.com".into(),
            None,
            GMAIL_METADATA,
            &Google::default(),
        )
        .await
        .unwrap();
        let scope = url
            .query_pairs()
            .find(|(key, _)| key == "scope")
            .unwrap()
            .1
            .into_owned();
        assert_eq!(scope, format!("openid email {GMAIL_METADATA}"));
        assert!(!scope.contains(GMAIL_SEND));
        assert!(
            !url.query_pairs()
                .any(|(key, _)| key == "include_granted_scopes")
        );
    }

    #[tokio::test]
    async fn readonly_discovery_requires_a_separate_broad_grant() {
        let (_, url) = PendingAuthorization::prepare_scope(
            "synthetic.apps.googleusercontent.com".into(),
            None,
            GMAIL_READONLY,
            &Google::default(),
        )
        .await
        .unwrap();
        let scope = url
            .query_pairs()
            .find(|(key, _)| key == "scope")
            .unwrap()
            .1
            .into_owned();
        assert_eq!(scope, format!("openid email {GMAIL_READONLY}"));
        assert!(!scope.contains(GMAIL_SEND));
        assert!(!scope.contains(GMAIL_METADATA));
    }

    #[test]
    fn verifier_has_pkce_length_and_entropy_source() {
        let first = random_token();
        let second = random_token();
        assert_eq!(first.len(), 43);
        assert_ne!(*first, *second);
    }

    #[tokio::test]
    async fn callback_requires_the_matching_unique_state_on_loopback() {
        let (pending, _) = PendingAuthorization::prepare_scope(
            "synthetic.apps.googleusercontent.com".into(),
            None,
            GMAIL_SEND,
            &Google::default(),
        )
        .await
        .unwrap();
        let address = pending.listener.local_addr().unwrap();
        let state = pending.state.to_string();
        let server = tokio::spawn(async move { pending.callback().await });
        for query in [
            "state=wrong&code=ignored".to_owned(),
            format!("state={state}&state={state}&code=ignored"),
            format!("state={state}&code=synthetic-code"),
        ] {
            let mut socket = TcpStream::connect(address).await.unwrap();
            socket
                .write_all(
                    format!("GET /oauth/callback?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
                        .as_bytes(),
                )
                .await
                .unwrap();
        }
        assert_eq!(server.await.unwrap().unwrap().as_str(), "synthetic-code");
    }
}
