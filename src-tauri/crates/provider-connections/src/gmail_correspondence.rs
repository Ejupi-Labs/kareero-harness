//! Stateless, explicitly admitted Gmail correspondence transport.
//! The native owner persists consent, claims, grants and receipts.

use crate::{
    Failure, Result,
    gmail::{self, GmailAccount},
    oauth::PendingAuthorization,
    vault::{SecretRef, Vault},
};
use reqwest::{Client, header};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Instant;
use url::Url;
use uuid::Uuid;

const MESSAGE_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages/";
const THREAD_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/threads/";
const LIST_URL: &str = "https://gmail.googleapis.com/gmail/v1/users/me/messages";

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadScope {
    Metadata,
    Readonly,
}

/// Native-only plan. Persist it privately before OAuth; never send it to the renderer.
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadGrantPlan {
    id: Uuid,
    parent_id: Uuid,
    parent_generation: Uuid,
    scope: ReadScope,
    refresh_ref: SecretRef,
}

/// Native-only grant. Its serialized form contains a vault reference and identity.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadGrant {
    plan: ReadGrantPlan,
    account: GmailAccount,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadGrantStatus {
    pub id: Uuid,
    pub account_id: Uuid,
    pub account_generation: Uuid,
    pub scope: ReadScope,
}

impl ReadGrantPlan {
    /// Reserve without network or vault I/O. The native owner persists the plan first.
    pub fn reserve(parent: &GmailAccount, scope: ReadScope) -> Result<Self> {
        parent.validate()?;
        Ok(Self {
            id: Uuid::new_v4(),
            parent_id: parent.id,
            parent_generation: parent.generation,
            scope,
            refresh_ref: SecretRef::fresh(),
        })
    }

    /// Native storage must reserve this ID and reference uniquely before OAuth.
    pub fn id(&self) -> Uuid {
        self.id
    }

    /// Native-only reference for the owner's private uniqueness and cleanup registry.
    pub fn secret_ref(&self) -> &SecretRef {
        &self.refresh_ref
    }
    fn validate(&self, parent: &GmailAccount) -> Result<()> {
        parent.validate()?;
        if self.id.get_version_num() != 4
            || self.parent_id != parent.id
            || self.parent_generation != parent.generation
            || !self.refresh_ref.valid()
            || self.refresh_ref == parent.refresh_token
            || parent.client_secret.as_ref() == Some(&self.refresh_ref)
        {
            return Err(Failure::Disconnected);
        }
        Ok(())
    }
    /// Cleanup remains possible after the parent account is disconnected. The
    /// owner must confirm the exact durable reservation and exclusive reference;
    /// this operation does not revoke a grant at Google.
    pub fn remove_reserved<V: Vault, C: Fn(&Self) -> Result<()>>(
        &self,
        vault: &V,
        check_reservation: C,
    ) -> Result<()> {
        if self.id.get_version_num() != 4
            || self.parent_id.get_version_num() != 4
            || self.parent_generation.get_version_num() != 4
            || !self.refresh_ref.valid()
        {
            return Err(Failure::InvalidInput);
        }
        check_reservation(self)?;
        vault.remove(&self.refresh_ref)
    }
}

impl ReadGrant {
    pub fn status(&self) -> ReadGrantStatus {
        ReadGrantStatus {
            id: self.plan.id,
            account_id: self.plan.parent_id,
            account_generation: self.plan.parent_generation,
            scope: self.plan.scope,
        }
    }
    pub fn validate(&self, parent: &GmailAccount, required: ReadScope) -> Result<()> {
        self.plan.validate(parent)?;
        self.account.validate()?;
        if self.plan.scope != required
            || self.account.google_subject != parent.google_subject
            || self.account.label != parent.label
            || self.account.client_id != parent.client_id
            || self.account.client_secret != parent.client_secret
            || self.account.refresh_token != self.plan.refresh_ref
        {
            return Err(Failure::Disconnected);
        }
        Ok(())
    }
}

/// Begin only after the person reviewed the scope and the owner stored `plan`.
/// The owner commits the returned grant or retains the plan for explicit cleanup.
pub async fn authorize_read<V: Vault, C: Fn() -> Result<()>>(
    parent: &GmailAccount,
    plan: &ReadGrantPlan,
    vault: &V,
    check: C,
) -> Result<ReadGrant> {
    plan.validate(parent)?;
    check()?;
    let pending = match plan.scope {
        ReadScope::Metadata => {
            PendingAuthorization::begin_metadata(
                parent.client_id.clone(),
                parent.client_secret.clone(),
            )
            .await?
        }
        ReadScope::Readonly => {
            PendingAuthorization::begin_readonly(
                parent.client_id.clone(),
                parent.client_secret.clone(),
            )
            .await?
        }
    };
    let account = pending
        .finish_reserved(vault, plan.refresh_ref.clone())
        .await?;
    let grant = ReadGrant {
        plan: plan.clone(),
        account,
    };
    if let Err(error) = grant.validate(parent, plan.scope).and_then(|_| check()) {
        vault.remove(&plan.refresh_ref)?;
        return Err(error);
    }
    Ok(grant)
}

/// Native-only data obtained from a reviewed, durable delivery record.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttemptBinding {
    pub account_id: Uuid,
    pub account_generation: Uuid,
    pub sent_provider_id: String,
    pub sent_message_id: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MessageMetadata {
    pub provider_id: String,
    pub from: Option<String>,
    pub subject: Option<String>,
    /// Header correlation is not proof of sender authenticity.
    pub correlation: Correlation,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Correlation {
    HeaderCandidate,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ThreadMetadata {
    pub thread_id: String,
    pub messages: Vec<MessageMetadata>,
    pub unlinked_count: usize,
    pub incomplete: bool,
}

/// A bounded scope reviewed and persisted by the native application owner.
/// The request is never assembled from model-supplied Gmail query syntax.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewedDiscovery {
    pub operation_id: Uuid,
    pub application_id: Uuid,
    pub account_id: Uuid,
    pub account_generation: Uuid,
    pub from_epoch: i64,
    pub until_epoch: i64,
    pub max_results: u8,
    pub discriminator: DiscoveryDiscriminator,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoveryDiscriminator {
    ExactMessageId(String),
    SenderAndReference {
        sender: String,
        reference: String,
    },
    /// An exact Gmail message ID separately selected by the person.
    SelectedMessage(String),
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CorrespondenceCandidate {
    pub provider_id: String,
    pub thread_id: String,
    pub from: Option<String>,
    pub subject: Option<String>,
    /// Header and query matches are not authenticated sender identity.
    pub state: CandidateState,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateState {
    NeedsReview,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DiscoveryResult {
    pub operation_id: Uuid,
    pub application_id: Uuid,
    pub candidates: Vec<CorrespondenceCandidate>,
    pub partial: bool,
}

fn discovery_url(review: &ReviewedDiscovery) -> Result<Url> {
    if [
        review.operation_id,
        review.application_id,
        review.account_id,
        review.account_generation,
    ]
    .iter()
    .any(|id| id.get_version_num() != 4)
        || review.from_epoch < 0
        || review.until_epoch <= review.from_epoch
        || review.until_epoch - review.from_epoch > 366 * 24 * 60 * 60
        || !(1..=10).contains(&review.max_results)
    {
        return Err(Failure::InvalidInput);
    }
    let subject = match &review.discriminator {
        DiscoveryDiscriminator::SelectedMessage(id) => {
            return endpoint(
                MESSAGE_URL,
                id,
                &[
                    "Message-ID",
                    "In-Reply-To",
                    "References",
                    "From",
                    "Subject",
                    "Date",
                ],
            );
        }
        DiscoveryDiscriminator::ExactMessageId(value) => {
            if !valid_message_id(value)
                || !value[1..value.len() - 1]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._+-@".contains(&b))
            {
                return Err(Failure::InvalidInput);
            }
            format!("rfc822msgid:{value}")
        }
        DiscoveryDiscriminator::SenderAndReference { sender, reference } => {
            if !sender.is_ascii()
                || sender.len() > 254
                || sender.matches('@').count() != 1
                || !sender
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._+-@".contains(&b))
                || sender.starts_with('@')
                || sender.ends_with('@')
                || !(8..=80).contains(&reference.len())
                || !reference
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            {
                return Err(Failure::InvalidInput);
            }
            format!("from:{sender} \"{reference}\"")
        }
    };
    let mut url = Url::parse(LIST_URL).map_err(|_| Failure::Unavailable)?;
    url.query_pairs_mut()
        .append_pair("maxResults", &review.max_results.to_string())
        .append_pair(
            "q",
            &format!(
                "{subject} after:{} before:{}",
                review.from_epoch, review.until_epoch
            ),
        );
    Ok(url)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}
fn valid_message_id(id: &str) -> bool {
    id.starts_with('<')
        && id.ends_with('>')
        && gmail::valid_header(id, 254)
        && id.is_ascii()
        && !id.bytes().any(|b| b.is_ascii_whitespace())
}

fn endpoint(base: &str, id: &str, headers: &[&str]) -> Result<Url> {
    if !valid_id(id) {
        return Err(Failure::InvalidInput);
    }
    let mut url = Url::parse(base).map_err(|_| Failure::Unavailable)?;
    url.path_segments_mut()
        .map_err(|_| Failure::Unavailable)?
        .pop_if_empty()
        .push(id);
    let mut query = url.query_pairs_mut();
    query.append_pair("format", "metadata");
    for name in headers {
        query.append_pair("metadataHeaders", name);
    }
    drop(query);
    Ok(url)
}

fn get_header<'a>(message: &'a Value, name: &str) -> Option<&'a str> {
    let headers = message["payload"]["headers"].as_array()?;
    if headers.len() > 64 {
        return None;
    }
    let mut found = None;
    for h in headers {
        if h["name"]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case(name))
        {
            let value = h["value"]
                .as_str()
                .filter(|v| gmail::valid_header(v, 2048))?;
            if found.replace(value).is_some() {
                return None;
            }
        }
    }
    found
}

fn header_sender_matches(header: &str, expected: &str) -> bool {
    let value = header.trim();
    let address = if let Some((display, rest)) = value.split_once('<') {
        if display.contains('>')
            || rest.matches('>').count() != 1
            || !rest.ends_with('>')
            || rest.contains('<')
        {
            return false;
        }
        &rest[..rest.len() - 1]
    } else {
        value
    };
    address.eq_ignore_ascii_case(expected)
}

fn matches_reviewed_discriminator(item: &Value, discriminator: &DiscoveryDiscriminator) -> bool {
    match discriminator {
        DiscoveryDiscriminator::SenderAndReference { sender, .. } => {
            get_header(item, "From").is_some_and(|from| header_sender_matches(from, sender))
        }
        DiscoveryDiscriminator::ExactMessageId(expected) => {
            get_header(item, "Message-ID") == Some(expected.as_str())
        }
        DiscoveryDiscriminator::SelectedMessage(_) => true,
    }
}

fn sent_thread(sent: &Value, binding: &AttemptBinding) -> Result<String> {
    if sent["id"].as_str() != Some(&binding.sent_provider_id)
        || !sent["labelIds"]
            .as_array()
            .is_some_and(|labels| labels.iter().any(|v| v == "SENT"))
        || get_header(sent, "Message-ID") != Some(binding.sent_message_id.as_str())
    {
        return Err(Failure::Unavailable);
    }
    sent["threadId"]
        .as_str()
        .filter(|id| valid_id(id))
        .map(str::to_owned)
        .ok_or(Failure::Unavailable)
}

fn project_thread(
    data: &Value,
    thread_id: &str,
    binding: &AttemptBinding,
) -> Result<ThreadMetadata> {
    if data["id"].as_str() != Some(thread_id) {
        return Err(Failure::Unavailable);
    }
    let messages = data["messages"]
        .as_array()
        .filter(|v| v.len() <= 128)
        .ok_or(Failure::Unavailable)?;
    if !messages.iter().any(|message| {
        message["id"].as_str() == Some(&binding.sent_provider_id)
            && get_header(message, "Message-ID") == Some(binding.sent_message_id.as_str())
    }) {
        return Err(Failure::Unavailable);
    }
    let mut result = Vec::new();
    let mut unlinked_count = 0;
    let mut seen = std::collections::HashSet::new();
    for message in messages {
        if message["threadId"].as_str() != Some(thread_id) {
            return Err(Failure::Unavailable);
        }
        let id = message["id"]
            .as_str()
            .filter(|id| valid_id(id))
            .ok_or(Failure::Unavailable)?;
        if !seen.insert(id) {
            return Err(Failure::Unavailable);
        }
        if id == binding.sent_provider_id {
            continue;
        }
        let correlated = get_header(message, "In-Reply-To").is_some_and(|v| {
            v.split_whitespace()
                .any(|part| part == binding.sent_message_id)
        }) || get_header(message, "References").is_some_and(|v| {
            v.split_whitespace()
                .any(|part| part == binding.sent_message_id)
        });
        if !correlated {
            unlinked_count += 1;
            continue;
        }
        result.push(MessageMetadata {
            provider_id: id.to_owned(),
            from: get_header(message, "From").map(str::to_owned),
            subject: get_header(message, "Subject").map(str::to_owned),
            correlation: Correlation::HeaderCandidate,
        });
    }
    Ok(ThreadMetadata {
        thread_id: thread_id.to_owned(),
        messages: result,
        unlinked_count,
        incomplete: unlinked_count != 0,
    })
}

async fn get_metadata(client: &Client, url: Url, token: &str) -> Result<Value> {
    let mut auth = header::HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| Failure::Unavailable)?;
    auth.set_sensitive(true);
    gmail::bounded(
        client
            .get(url)
            .header(header::AUTHORIZATION, auth)
            .send()
            .await
            .map_err(|_| Failure::Unavailable)?,
    )
    .await
}

async fn collect_candidates<F, Fut, C>(
    review: &ReviewedDiscovery,
    deadline: Instant,
    check: C,
    mut get: F,
) -> Result<DiscoveryResult>
where
    F: FnMut(Url) -> Fut,
    Fut: std::future::Future<Output = Result<Value>>,
    C: Fn() -> Result<()>,
{
    let url = discovery_url(review)?;
    check()?;
    if Instant::now() >= deadline {
        return Err(Failure::Timeout);
    }
    let listing = get(url).await?;
    check()?;
    if Instant::now() >= deadline {
        return Err(Failure::Timeout);
    }
    if let DiscoveryDiscriminator::SelectedMessage(id) = &review.discriminator {
        if listing["id"].as_str() != Some(id.as_str()) {
            return Err(Failure::Unavailable);
        }
        let thread = listing["threadId"]
            .as_str()
            .filter(|v| valid_id(v))
            .ok_or(Failure::Unavailable)?;
        return Ok(DiscoveryResult {
            operation_id: review.operation_id,
            application_id: review.application_id,
            candidates: vec![CorrespondenceCandidate {
                provider_id: id.clone(),
                thread_id: thread.to_owned(),
                from: get_header(&listing, "From").map(str::to_owned),
                subject: get_header(&listing, "Subject").map(str::to_owned),
                state: CandidateState::NeedsReview,
            }],
            partial: false,
        });
    }
    let mut partial = listing.get("nextPageToken").is_some_and(|v| !v.is_null());
    let entries = match listing.get("messages") {
        None => {
            if listing["resultSizeEstimate"].as_u64() != Some(0) {
                partial = true;
            }
            Vec::new()
        }
        Some(Value::Array(entries)) if entries.len() <= usize::from(review.max_results) => {
            entries.clone()
        }
        _ => return Err(Failure::Unavailable),
    };
    let mut candidates: Vec<CorrespondenceCandidate> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        let id = entry["id"]
            .as_str()
            .filter(|v| valid_id(v))
            .ok_or(Failure::Unavailable)?;
        let thread = entry["threadId"]
            .as_str()
            .filter(|v| valid_id(v))
            .ok_or(Failure::Unavailable)?;
        if !seen.insert(id.to_owned()) {
            partial = true;
            continue;
        }
        check()?;
        if Instant::now() >= deadline {
            return Err(Failure::Timeout);
        }
        let item = get(endpoint(
            MESSAGE_URL,
            id,
            &[
                "Message-ID",
                "In-Reply-To",
                "References",
                "From",
                "Subject",
                "Date",
            ],
        )?)
        .await?;
        check()?;
        if Instant::now() >= deadline {
            return Err(Failure::Timeout);
        }
        if item["id"].as_str() != Some(id) || item["threadId"].as_str() != Some(thread) {
            return Err(Failure::Unavailable);
        }
        if !matches_reviewed_discriminator(&item, &review.discriminator) {
            partial = true;
            continue;
        }
        candidates.push(CorrespondenceCandidate {
            provider_id: id.to_owned(),
            thread_id: thread.to_owned(),
            from: get_header(&item, "From").map(str::to_owned),
            subject: get_header(&item, "Subject").map(str::to_owned),
            state: CandidateState::NeedsReview,
        });
    }
    if Instant::now() >= deadline {
        return Err(Failure::Timeout);
    }
    Ok(DiscoveryResult {
        operation_id: review.operation_id,
        application_id: review.application_id,
        candidates,
        partial,
    })
}

/// One admitted logical read: resolve the exact sent message and its thread.
/// The native owner is responsible for one-use admission and durable settlement.
pub async fn read_for_attempt<V: Vault, C: Fn() -> Result<()> + Sync>(
    parent: &GmailAccount,
    grant: &ReadGrant,
    binding: &AttemptBinding,
    vault: &V,
    deadline: Instant,
    check: C,
) -> Result<ThreadMetadata> {
    grant.validate(parent, ReadScope::Metadata)?;
    if binding.account_id != parent.id
        || binding.account_generation != parent.generation
        || !valid_id(&binding.sent_provider_id)
        || !valid_message_id(&binding.sent_message_id)
    {
        return Err(Failure::InvalidInput);
    }
    if deadline <= Instant::now() {
        return Err(Failure::Timeout);
    }
    tokio::time::timeout_at(deadline.into(), async {
        check()?;
        let client = gmail::client()?;
        let token =
            gmail::correspondence_token(&grant.account, vault, &client, deadline, &check).await?;
        check()?;
        if Instant::now() >= deadline {
            return Err(Failure::Timeout);
        }
        let sent = get_metadata(
            &client,
            endpoint(MESSAGE_URL, &binding.sent_provider_id, &["Message-ID"])?,
            &token,
        )
        .await?;
        let thread_id = sent_thread(&sent, binding)?;
        check()?;
        if Instant::now() >= deadline {
            return Err(Failure::Timeout);
        }
        let thread = get_metadata(
            &client,
            endpoint(
                THREAD_URL,
                &thread_id,
                &["Message-ID", "In-Reply-To", "References", "From", "Subject"],
            )?,
            &token,
        )
        .await?;
        let result = project_thread(&thread, &thread_id, binding)?;
        check()?;
        if Instant::now() >= deadline {
            return Err(Failure::Timeout);
        }
        Ok(result)
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

/// Narrowly reviewed candidate search; results remain unconfirmed and never authorize send.
pub async fn discover_candidates<V: Vault, C: Fn() -> Result<()> + Sync>(
    parent: &GmailAccount,
    grant: &ReadGrant,
    review: &ReviewedDiscovery,
    vault: &V,
    deadline: Instant,
    check: C,
) -> Result<DiscoveryResult> {
    grant.validate(parent, ReadScope::Readonly)?;
    discovery_url(review)?;
    if review.account_id != parent.id || review.account_generation != parent.generation {
        return Err(Failure::Disconnected);
    }
    if deadline <= Instant::now() {
        return Err(Failure::Timeout);
    }
    tokio::time::timeout_at(deadline.into(), async {
        check()?;
        let client = gmail::client()?;
        let token = std::sync::Arc::new(
            gmail::correspondence_token(&grant.account, vault, &client, deadline, &check).await?,
        );
        collect_candidates(review, deadline, check, move |url| {
            let client = client.clone();
            let token = token.clone();
            async move { get_metadata(&client, url, &token).await }
        })
        .await
    })
    .await
    .map_err(|_| Failure::Timeout)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{collections::VecDeque, time::Duration};

    fn account() -> GmailAccount {
        GmailAccount {
            id: Uuid::new_v4(),
            generation: Uuid::new_v4(),
            google_subject: "synthetic-subject".into(),
            label: "person@example.org".into(),
            client_id: "synthetic.apps.googleusercontent.com".into(),
            client_secret: None,
            refresh_token: SecretRef::fresh(),
        }
    }
    fn grant(parent: &GmailAccount, scope: ReadScope) -> ReadGrant {
        let plan = ReadGrantPlan::reserve(parent, scope).unwrap();
        let mut read_account = parent.clone();
        read_account.id = Uuid::new_v4();
        read_account.generation = Uuid::new_v4();
        read_account.refresh_token = plan.refresh_ref.clone();
        ReadGrant {
            plan,
            account: read_account,
        }
    }
    #[test]
    fn grant_scope_and_parent_generation_are_exact() {
        let parent = account();
        let grant = grant(&parent, ReadScope::Metadata);
        assert!(grant.validate(&parent, ReadScope::Metadata).is_ok());
        assert!(grant.validate(&parent, ReadScope::Readonly).is_err());
        let mut changed = parent.clone();
        changed.generation = Uuid::new_v4();
        assert!(grant.validate(&changed, ReadScope::Metadata).is_err());
        let status = serde_json::to_string(&grant.status()).unwrap();
        assert!(!status.contains("synthetic-subject"));
        assert!(!status.contains(grant.plan.refresh_ref.id().as_str()));
    }

    #[test]
    fn interrupted_grant_cleanup_requires_the_owner_reservation() {
        struct VaultProbe(std::sync::Mutex<Vec<String>>);
        impl Vault for VaultProbe {
            fn put(&self, _: &SecretRef, _: &[u8]) -> Result<()> {
                unreachable!()
            }
            fn get(&self, _: &SecretRef) -> Result<zeroize::Zeroizing<Vec<u8>>> {
                unreachable!()
            }
            fn remove(&self, id: &SecretRef) -> Result<()> {
                self.0.lock().unwrap().push(id.id());
                Ok(())
            }
        }
        let parent = account();
        let plan = ReadGrantPlan::reserve(&parent, ReadScope::Metadata).unwrap();
        let vault = VaultProbe(std::sync::Mutex::new(Vec::new()));
        assert!(
            plan.remove_reserved(&vault, |_| Err(Failure::Disconnected))
                .is_err()
        );
        assert!(vault.0.lock().unwrap().is_empty());
        // The parent may have been disconnected; the durable reservation is
        // sufficient only when the owner confirms this exact reference.
        plan.remove_reserved(&vault, |observed| {
            if observed.id() == plan.id() && observed.secret_ref() == plan.secret_ref() {
                Ok(())
            } else {
                Err(Failure::Disconnected)
            }
        })
        .unwrap();
        assert_eq!(*vault.0.lock().unwrap(), vec![plan.secret_ref().id()]);
    }
    #[test]
    fn thread_projection_omits_unlinked_headers_and_rejects_duplicate_ids() {
        let parent = account();
        let binding = AttemptBinding {
            account_id: parent.id,
            account_generation: parent.generation,
            sent_provider_id: "sent123".into(),
            sent_message_id: "<attempt@example.org>".into(),
        };
        let sent = json!({"id":"sent123","threadId":"thread123","labelIds":["SENT"],
            "payload":{"headers":[{"name":"Message-ID","value":"<attempt@example.org>"}]}});
        assert_eq!(sent_thread(&sent, &binding).unwrap(), "thread123");
        let reply = json!({"id":"reply123","threadId":"thread123","payload":{"body":{"data":"SECRET_BODY"},
            "headers":[{"name":"In-Reply-To","value":"<attempt@example.org>"},{"name":"Subject","value":"Synthetic reply"}]}});
        let other = json!({"id":"other123","threadId":"thread123","payload":{"headers":[
            {"name":"From","value":"unrelated@example.org"},{"name":"Subject","value":"Synthetic unrelated"}]}});
        let thread = json!({"id":"thread123","messages":[sent,reply,other]});
        let result = project_thread(&thread, "thread123", &binding).unwrap();
        assert_eq!(result.messages.len(), 1);
        assert!(matches!(
            result.messages[0].correlation,
            Correlation::HeaderCandidate
        ));
        assert_eq!(result.unlinked_count, 1);
        assert!(result.incomplete);
        let wire = serde_json::to_string(&result).unwrap();
        for forbidden in [
            "SECRET_BODY",
            "other123",
            "unrelated@example.org",
            "Synthetic unrelated",
        ] {
            assert!(!wire.contains(forbidden));
        }
        let mut duplicate = thread.clone();
        let other = duplicate["messages"][2].clone();
        duplicate["messages"].as_array_mut().unwrap().push(other);
        assert!(project_thread(&duplicate, "thread123", &binding).is_err());
    }
    #[tokio::test]
    async fn reviewed_new_thread_and_spoof_are_never_auto_linked() {
        let parent = account();
        let review = ReviewedDiscovery {
            operation_id: Uuid::new_v4(),
            application_id: Uuid::new_v4(),
            account_id: parent.id,
            account_generation: parent.generation,
            from_epoch: 1_700_000_000,
            until_epoch: 1_700_100_000,
            max_results: 5,
            discriminator: DiscoveryDiscriminator::SenderAndReference {
                sender: "contact@example.org".into(),
                reference: "role-123456".into(),
            },
        };
        let requests = std::cell::Cell::new(0);
        let responses = std::cell::RefCell::new(VecDeque::from([
            json!({"messages":[{"id":"reply123","threadId":"newthread"},{"id":"spoof456","threadId":"otherthread"}]}),
            json!({"id":"reply123","threadId":"newthread","payload":{"headers":[{"name":"From","value":"Contact <contact@example.org>"}]}}),
            json!({"id":"spoof456","threadId":"otherthread","payload":{"headers":[{"name":"From","value":"Contact <spoof@example.org>"}]}}),
        ]));
        let result = collect_candidates(
            &review,
            Instant::now() + Duration::from_secs(5),
            || Ok(()),
            |url| {
                assert_eq!(url.host_str(), Some("gmail.googleapis.com"));
                requests.set(requests.get() + 1);
                std::future::ready(Ok(responses.borrow_mut().pop_front().unwrap()))
            },
        )
        .await
        .unwrap();
        assert_eq!(requests.get(), 3);
        assert_eq!(result.candidates.len(), 1);
        assert_eq!(result.candidates[0].thread_id, "newthread");
        assert!(matches!(
            result.candidates[0].state,
            CandidateState::NeedsReview
        ));
        assert!(result.partial);
    }
    #[tokio::test]
    async fn revoked_or_expired_admission_stops_before_transport() {
        let parent = account();
        let review = ReviewedDiscovery {
            operation_id: Uuid::new_v4(),
            application_id: Uuid::new_v4(),
            account_id: parent.id,
            account_generation: parent.generation,
            from_epoch: 1_700_000_000,
            until_epoch: 1_700_100_000,
            max_results: 5,
            discriminator: DiscoveryDiscriminator::SelectedMessage("message123".into()),
        };
        let result = collect_candidates(
            &review,
            Instant::now() + Duration::from_secs(5),
            || Err(Failure::Disconnected),
            |_| -> std::future::Ready<Result<Value>> { panic!("no read after revocation") },
        )
        .await;
        assert!(matches!(result, Err(Failure::Disconnected)));
        let result = collect_candidates(
            &review,
            Instant::now(),
            || Ok(()),
            |_| -> std::future::Ready<Result<Value>> { panic!("no read after expiry") },
        )
        .await;
        assert!(matches!(result, Err(Failure::Timeout)));
    }
}
