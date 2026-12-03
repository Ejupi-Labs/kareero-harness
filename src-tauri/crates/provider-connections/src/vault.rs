use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Failure, Result};

const SERVICE: &str = "com.ejupilabs.kareero.connections";
const MAX_SECRET: usize = 16 * 1024;

/// A reference is non-secret, but is never interpreted as an arbitrary vault name.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct SecretRef(Uuid);

impl SecretRef {
    pub fn fresh() -> Self {
        Self(Uuid::new_v4())
    }

    pub fn parse(value: &str) -> Result<Self> {
        let id = Uuid::parse_str(value).map_err(|_| Failure::InvalidInput)?;
        if id.get_version_num() != 4 || id.to_string() != value {
            return Err(Failure::InvalidInput);
        }
        Ok(Self(id))
    }

    pub fn id(&self) -> String {
        self.0.to_string()
    }

    pub fn valid(&self) -> bool {
        self.0.get_version_num() == 4
    }
}

/// Callers receive owned zeroizing bytes; a renderer must never receive this trait.
pub trait Vault: Send + Sync {
    fn put(&self, id: &SecretRef, value: &[u8]) -> Result<()>;
    fn get(&self, id: &SecretRef) -> Result<Zeroizing<Vec<u8>>>;
    fn remove(&self, id: &SecretRef) -> Result<()>;
}

/// OS credential manager: Windows Credential Manager, macOS Keychain, or
/// Linux Secret Service. No filesystem or in-memory fallback is used.
pub struct SystemVault {
    gate: Mutex<()>,
}

impl Default for SystemVault {
    fn default() -> Self {
        Self {
            gate: Mutex::new(()),
        }
    }
}

impl SystemVault {
    fn entry(id: &SecretRef) -> Result<keyring::Entry> {
        keyring::Entry::new(SERVICE, &id.id()).map_err(|_| Failure::VaultUnavailable)
    }
}

impl Vault for SystemVault {
    fn put(&self, id: &SecretRef, value: &[u8]) -> Result<()> {
        if value.is_empty() || value.len() > MAX_SECRET {
            return Err(Failure::InvalidInput);
        }
        let _guard = self.gate.lock().map_err(|_| Failure::VaultUnavailable)?;
        Self::entry(id)?
            .set_secret(value)
            .map_err(|_| Failure::VaultUnavailable)
    }

    fn get(&self, id: &SecretRef) -> Result<Zeroizing<Vec<u8>>> {
        let _guard = self.gate.lock().map_err(|_| Failure::VaultUnavailable)?;
        let bytes = Self::entry(id)?.get_secret().map_err(|error| match error {
            keyring::Error::NoEntry => Failure::NotConfigured,
            _ => Failure::VaultUnavailable,
        })?;
        let bytes = Zeroizing::new(bytes);
        if bytes.is_empty() || bytes.len() > MAX_SECRET {
            return Err(Failure::VaultUnavailable);
        }
        Ok(bytes)
    }

    fn remove(&self, id: &SecretRef) -> Result<()> {
        let _guard = self.gate.lock().map_err(|_| Failure::VaultUnavailable)?;
        match Self::entry(id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(Failure::VaultUnavailable),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "creates and removes a unique synthetic system credential"]
    fn synthetic_system_credential_round_trip() {
        let vault = SystemVault::default();
        let id = SecretRef::fresh();
        vault.put(&id, b"synthetic-private-value").unwrap();
        let read = vault.get(&id).unwrap();
        assert_eq!(&**read, b"synthetic-private-value");
        vault.remove(&id).unwrap();
        assert!(matches!(vault.get(&id), Err(Failure::NotConfigured)));
    }
}
