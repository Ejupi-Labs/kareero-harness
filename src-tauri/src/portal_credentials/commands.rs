use super::{Vault, types::*};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{Manager, State, WebviewWindow};
use zeroize::Zeroizing;

const REVIEW_DURATION: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(crate) struct PreparationReviews(Mutex<Option<Review>>);

struct Review {
    id: String,
    window: String,
    expires: Instant,
    identity: Identity,
    policy: Policy,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReviewReceipt {
    review_id: String,
    identity: Identity,
    policy: Policy,
    expires_in_seconds: u64,
}

impl PreparationReviews {
    fn review(&self, window: String, identity: Identity, policy: Policy) -> Result<ReviewReceipt> {
        let identity = identity.canonical()?;
        if !policy.allows_preparation() {
            return Err(Failure::AuthorityRequired);
        }
        let review_id = fresh();
        let receipt = ReviewReceipt {
            review_id: review_id.clone(),
            identity: identity.clone(),
            policy: policy.clone(),
            expires_in_seconds: REVIEW_DURATION.as_secs(),
        };
        *self.0.lock().map_err(|_| Failure::Unavailable)? = Some(Review {
            id: review_id,
            window,
            expires: Instant::now() + REVIEW_DURATION,
            identity,
            policy,
        });
        Ok(receipt)
    }

    fn claim(&self, id: &str, window: &str) -> Result<Review> {
        super::types::id(id)?;
        let mut pending = self.0.lock().map_err(|_| Failure::Unavailable)?;
        let review = pending
            .as_ref()
            .filter(|item| item.id == id && item.window == window)
            .ok_or(Failure::AuthorityRequired)?;
        if Instant::now() >= review.expires {
            *pending = None;
            return Err(Failure::AuthorityExpired);
        }
        pending.take().ok_or(Failure::AuthorityRequired)
    }
}

fn vault(window: &WebviewWindow) -> Result<Vault> {
    if window.label() != "main" {
        return Err(Failure::AuthorityRequired);
    }
    let profile = window
        .path()
        .app_local_data_dir()
        .map_err(|_| Failure::Unavailable)?;
    Vault::new(profile)
}

fn foreground(window: &WebviewWindow) -> Result<()> {
    prompt_parent(window).map(|_| ())
}

#[cfg(windows)]
fn require_foreground(parent: isize) -> Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // The top-level Win32 window remains foreground while WebView2 owns keyboard focus.
    // SAFETY: this reads the current foreground handle without borrowing window memory.
    if parent == 0 || unsafe { GetForegroundWindow() } as isize != parent {
        return Err(Failure::AuthorityRequired);
    }
    Ok(())
}

fn prompt_parent(window: &WebviewWindow) -> Result<isize> {
    #[cfg(windows)]
    {
        let parent = window.hwnd().map_err(|_| Failure::Unavailable)?.0 as isize;
        require_foreground(parent)?;
        Ok(parent)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        Err(Failure::Unsupported)
    }
}

fn prompt(parent: isize, identity: &Identity) -> Result<Zeroizing<Vec<u8>>> {
    #[cfg(windows)]
    {
        use provider_connections::{Failure as DeviceFailure, vault::prompt_portal_password};
        require_foreground(parent)?;
        let password = prompt_portal_password(
            parent,
            &identity.origin,
            identity.realm.key(),
            &identity.account,
        )
        .map_err(|failure| match failure {
            DeviceFailure::Cancelled => Failure::Cancelled,
            DeviceFailure::InvalidInput => Failure::InvalidInput,
            _ => Failure::Unavailable,
        })?;
        validate_secret(password.as_bytes())?;
        Ok(Zeroizing::new(password.as_bytes().to_vec()))
    }
    #[cfg(not(windows))]
    {
        let _ = (parent, identity);
        Err(Failure::Unsupported)
    }
}

async fn local<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| Failure::Unavailable)?
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Item {
    credential_ref: String,
    expected_revision: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct NewCredential {
    identity: Identity,
    mutation_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Mutation {
    credential_ref: String,
    expected_revision: u32,
    mutation_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Enable {
    credential_ref: String,
    expected_revision: u32,
    mutation_id: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SetPolicy {
    credential_ref: String,
    expected_revision: u32,
    mutation_id: String,
    policy: Policy,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Prepare {
    identity: Identity,
    policy: Policy,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Stage {
    review_id: String,
}

#[tauri::command]
pub(crate) async fn portal_credentials_list(window: WebviewWindow) -> Result<Inventory> {
    let vault = vault(&window)?;
    local(move || vault.inventory()).await
}

#[tauri::command]
pub(crate) async fn portal_credentials_check(
    window: WebviewWindow,
    input: Item,
) -> Result<Option<Credential>> {
    let vault = vault(&window)?;
    local(move || vault.check(&input.credential_ref, input.expected_revision)).await
}

#[tauri::command]
pub(crate) async fn portal_credentials_add(
    window: WebviewWindow,
    input: NewCredential,
) -> Result<Credential> {
    let vault = vault(&window)?;
    let parent = prompt_parent(&window)?;
    local(move || {
        vault.new_entry(
            input.identity,
            &input.mutation_id,
            Policy::uniform(Decision::Manual),
            None,
            |identity| prompt(parent, identity),
        )
    })
    .await
}

#[tauri::command]
pub(crate) async fn portal_credentials_replace(
    window: WebviewWindow,
    input: Mutation,
) -> Result<Credential> {
    let vault = vault(&window)?;
    let parent = prompt_parent(&window)?;
    local(move || {
        vault.replace(
            &input.credential_ref,
            input.expected_revision,
            &input.mutation_id,
            |identity| prompt(parent, identity),
        )
    })
    .await
}

#[tauri::command]
pub(crate) async fn portal_credentials_set_enabled(
    window: WebviewWindow,
    input: Enable,
) -> Result<Credential> {
    let vault = vault(&window)?;
    foreground(&window)?;
    local(move || {
        vault.update(
            &input.credential_ref,
            input.expected_revision,
            &input.mutation_id,
            |row| {
                row.enabled = input.enabled;
            },
        )
    })
    .await
}

#[tauri::command]
pub(crate) async fn portal_credentials_set_policy(
    window: WebviewWindow,
    input: SetPolicy,
) -> Result<Credential> {
    let vault = vault(&window)?;
    foreground(&window)?;
    local(move || {
        vault.update(
            &input.credential_ref,
            input.expected_revision,
            &input.mutation_id,
            |row| {
                row.policy = input.policy;
            },
        )
    })
    .await
}

#[tauri::command]
pub(crate) async fn portal_credentials_remove(
    window: WebviewWindow,
    input: Mutation,
) -> Result<Option<Credential>> {
    let vault = vault(&window)?;
    foreground(&window)?;
    local(move || {
        vault.remove(
            &input.credential_ref,
            input.expected_revision,
            &input.mutation_id,
        )
    })
    .await
}

#[tauri::command]
pub(crate) async fn portal_credentials_review_preparation(
    window: WebviewWindow,
    reviews: State<'_, PreparationReviews>,
    input: Prepare,
) -> Result<ReviewReceipt> {
    let vault = vault(&window)?;
    foreground(&window)?;
    if !local(move || Ok(vault.inventory()?.local_preparation)).await? {
        return Err(Failure::Unsupported);
    }
    reviews.review(window.label().to_owned(), input.identity, input.policy)
}

#[tauri::command]
pub(crate) async fn portal_credentials_stage_registration(
    window: WebviewWindow,
    reviews: State<'_, PreparationReviews>,
    input: Stage,
) -> Result<Credential> {
    let vault = vault(&window)?;
    foreground(&window)?;
    let review = reviews.claim(&input.review_id, window.label())?;
    local(move || {
        vault.new_entry(
            review.identity,
            &review.id,
            review.policy,
            Some(fresh()),
            |_| generate(),
        )
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreground_reviews_are_exact_one_use_and_capability_checked() {
        let reviews = PreparationReviews::default();
        let identity = Identity {
            origin: "HTTPS://example.test:443/".into(),
            realm: Realm::Tenant { key: "t-1".into() },
            account: "Case".into(),
        };
        let mut policy = Policy::uniform(Decision::Review);
        policy.stage_candidate = Decision::Manual;
        assert!(matches!(
            reviews.review("main".into(), identity.clone(), policy),
            Err(Failure::AuthorityRequired)
        ));
        let reviewed = reviews
            .review("main".into(), identity, Policy::uniform(Decision::Review))
            .unwrap();
        assert_eq!(reviewed.identity.origin, "https://example.test");
        assert!(matches!(
            reviews.claim(&reviewed.review_id, "different"),
            Err(Failure::AuthorityRequired)
        ));
        let granted = reviews.claim(&reviewed.review_id, "main").unwrap();
        assert_eq!(granted.identity, reviewed.identity);
        assert!(matches!(
            reviews.claim(&reviewed.review_id, "main"),
            Err(Failure::AuthorityRequired)
        ));
    }

    #[test]
    fn mutations_do_not_deserialize_password_fields() {
        assert!(serde_json::from_value::<NewCredential>(serde_json::json!({
            "identity": {"origin": "https://example.test", "realm": {"kind":"single"}, "account":"Case"},
            "mutationId": fresh(),
            "password": null,
        })).is_err());
    }
}
