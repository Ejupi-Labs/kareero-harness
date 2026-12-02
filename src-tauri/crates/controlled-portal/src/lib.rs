//! Credential and human prerequisites for the single, application-owned test portal.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use uuid::Uuid;
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;
#[cfg(all(windows, feature = "owned-vault-test"))]
pub use windows::OwnedFixtureCredential;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Binding {
    attempt_id: String,
    preview_id: String,
    payload_sha256: String,
    destination_id: String,
}

impl Binding {
    /// Called by the desktop with identities from its revalidated native approval.
    pub fn from_approved_parts(
        attempt_id: &str,
        preview_id: &str,
        payload_sha256: &str,
        destination_id: &str,
    ) -> Option<Self> {
        let canonical = |id: &str| {
            Uuid::parse_str(id)
                .is_ok_and(|value| value.get_version_num() == 4 && value.to_string() == id)
        };
        if !canonical(attempt_id)
            || !canonical(preview_id)
            || !canonical(destination_id)
            || payload_sha256.len() != 64
            || !payload_sha256
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return None;
        }
        Some(Self {
            attempt_id: attempt_id.into(),
            preview_id: preview_id.into(),
            payload_sha256: payload_sha256.into(),
            destination_id: destination_id.into(),
        })
    }

    pub fn attempt_id(&self) -> &str {
        &self.attempt_id
    }
    pub fn preview_id(&self) -> &str {
        &self.preview_id
    }
    pub fn payload_sha256(&self) -> &str {
        &self.payload_sha256
    }

    fn hash(&self, domain: &[u8], extra: &[u8]) -> [u8; 32] {
        let mut hash = Sha256::new();
        for field in [
            domain,
            self.attempt_id.as_bytes(),
            self.preview_id.as_bytes(),
            self.payload_sha256.as_bytes(),
            self.destination_id.as_bytes(),
            extra,
        ] {
            hash.update((field.len() as u32).to_be_bytes());
            hash.update(field);
        }
        hash.finalize().into()
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(result, "{byte:02x}").expect("writing to a String");
    }
    result
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Unregistered,
    Enrolled,
    HumanStepRequired,
    Ready,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Status {
    pub attempt_id: String,
    pub preview_id: Option<String>,
    pub payload_sha256: Option<String>,
    pub state: State,
}

impl Status {
    fn checked(self, binding: &Binding) -> Result<State, Failure> {
        let matches = match self.state {
            State::Unregistered => self.preview_id.is_none() && self.payload_sha256.is_none(),
            _ => {
                self.preview_id.as_deref() == Some(binding.preview_id())
                    && self.payload_sha256.as_deref() == Some(binding.payload_sha256())
            }
        };
        if self.attempt_id == binding.attempt_id && matches {
            Ok(self.state)
        } else {
            Err(Failure::ApprovalMismatch)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Failure {
    PlatformUnavailable,
    VaultUnavailable,
    CredentialMissing,
    CredentialMismatch,
    ApprovalMismatch,
    StatusUnavailable,
    OutcomeUnknown,
}

/// Bound by the native desktop to the fixed, authenticated controlled listener.
/// The application submission and receiver-operator methods are intentionally separate.
pub trait PortalConnection: Sync {
    fn authorize(&self, binding: &Binding) -> impl Future<Output = Result<(), Failure>> + Send;
    fn status(&self, binding: &Binding) -> impl Future<Output = Result<Status, Failure>> + Send;
    fn enroll(
        &self,
        binding: &Binding,
        verifier: &str,
    ) -> impl Future<Output = Result<Status, Failure>> + Send;
    fn verify(
        &self,
        binding: &Binding,
        proof: &str,
    ) -> impl Future<Output = Result<Status, Failure>> + Send;
}

type Secret = Zeroizing<[u8; 32]>;
trait Vault: Sync {
    fn load(
        &self,
        binding: &Binding,
        provision: bool,
    ) -> impl Future<Output = Result<Secret, Failure>> + Send;
}

struct SystemVault;

#[cfg(not(windows))]
impl Vault for SystemVault {
    async fn load(&self, _: &Binding, _: bool) -> Result<Secret, Failure> {
        Err(Failure::PlatformUnavailable)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Check,
    SetUp,
    Use,
}

pub async fn checkpoint(
    connection: &impl PortalConnection,
    binding: &Binding,
    action: Action,
) -> Result<State, Failure> {
    advance(connection, &SystemVault, binding, action).await
}

async fn advance(
    connection: &impl PortalConnection,
    vault: &impl Vault,
    binding: &Binding,
    action: Action,
) -> Result<State, Failure> {
    let state = connection.status(binding).await?.checked(binding)?;
    let (state, returned) = match (state, action) {
        (State::Unregistered, Action::SetUp) => {
            connection.authorize(binding).await?;
            let secret = vault.load(binding, true).await?;
            let proof = Zeroizing::new(
                binding.hash(b"Kareero controlled portal proof v1", secret.as_ref()),
            );
            let verifier = hex(&Sha256::digest(proof.as_ref()));
            connection.authorize(binding).await?;
            (
                State::Enrolled,
                connection.enroll(binding, &verifier).await?,
            )
        }
        (State::Enrolled, Action::Use) => {
            connection.authorize(binding).await?;
            let secret = vault.load(binding, false).await?;
            let bytes = Zeroizing::new(
                binding.hash(b"Kareero controlled portal proof v1", secret.as_ref()),
            );
            let proof = Zeroizing::new(hex(bytes.as_ref()));
            connection.authorize(binding).await?;
            (
                State::HumanStepRequired,
                connection.verify(binding, &proof).await?,
            )
        }
        _ => return Ok(state),
    };
    let observed = returned.checked(binding)?;
    match (state, observed) {
        (State::Enrolled, State::Enrolled | State::HumanStepRequired | State::Ready)
        | (State::HumanStepRequired, State::HumanStepRequired | State::Ready) => Ok(observed),
        _ => Err(Failure::OutcomeUnknown),
    }
}
