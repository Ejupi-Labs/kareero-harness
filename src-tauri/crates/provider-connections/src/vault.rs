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

/// Native-only purposes. The renderer never receives the entered value.
#[derive(Clone, Copy)]
pub enum SecretPurpose {
    OpenAiApiKey,
    GoogleClientSecret,
}

/// Native-only secret entry. On unsupported platforms callers must report it.
#[cfg(windows)]
pub fn prompt_secret<V: Vault>(vault: &V, purpose: SecretPurpose) -> Result<SecretRef> {
    use windows_sys::Win32::Security::Credentials::{
        CREDUI_FLAGS_ALWAYS_SHOW_UI, CREDUI_FLAGS_DO_NOT_PERSIST,
        CREDUI_FLAGS_EXCLUDE_CERTIFICATES, CREDUI_FLAGS_GENERIC_CREDENTIALS,
        CREDUI_FLAGS_KEEP_USERNAME, CREDUI_INFOW, CredUIPromptForCredentialsW,
    };
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }
    let (target_text, caption_text, message_text) = match purpose {
        SecretPurpose::OpenAiApiKey => (
            "Kareero OpenAI API key",
            "Kareero: connect OpenAI",
            "Enter your OpenAI API key in the password field. Kareero stores it in Windows Credential Manager.",
        ),
        SecretPurpose::GoogleClientSecret => (
            "Kareero Google OAuth client secret",
            "Kareero: configure Gmail",
            "Enter your Google OAuth desktop client secret in the password field. Kareero stores it in Windows Credential Manager.",
        ),
    };
    let target = wide(target_text);
    let caption = wide(caption_text);
    let message = wide(message_text);
    let mut username = [0u16; 257];
    for (slot, unit) in username.iter_mut().zip("Secret".encode_utf16()) {
        *slot = unit;
    }
    let mut password = Zeroizing::new([0u16; 257]);
    let mut save = 0;
    let info = CREDUI_INFOW {
        cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
        hwndParent: std::ptr::null_mut(),
        pszMessageText: message.as_ptr(),
        pszCaptionText: caption.as_ptr(),
        hbmBanner: std::ptr::null_mut(),
    };
    // SAFETY: all pointers refer to NUL-terminated inputs or writable buffers
    // of the declared length for the duration of this synchronous OS call.
    let status = unsafe {
        CredUIPromptForCredentialsW(
            &info,
            target.as_ptr(),
            std::ptr::null(),
            0,
            username.as_mut_ptr(),
            username.len() as u32,
            password.as_mut_ptr(),
            password.len() as u32,
            &mut save,
            CREDUI_FLAGS_GENERIC_CREDENTIALS
                | CREDUI_FLAGS_DO_NOT_PERSIST
                | CREDUI_FLAGS_ALWAYS_SHOW_UI
                | CREDUI_FLAGS_EXCLUDE_CERTIFICATES
                | CREDUI_FLAGS_KEEP_USERNAME,
        )
    };
    if status == 1223 {
        return Err(Failure::Cancelled);
    }
    if status != 0 {
        return Err(Failure::Unavailable);
    }
    let len = password
        .iter()
        .position(|unit| *unit == 0)
        .ok_or(Failure::InvalidInput)?;
    let key =
        Zeroizing::new(String::from_utf16(&password[..len]).map_err(|_| Failure::InvalidInput)?);
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Failure::InvalidInput);
    }
    let reference = SecretRef::fresh();
    vault.put(&reference, key.as_bytes())?;
    Ok(reference)
}

#[cfg(not(windows))]
pub fn prompt_secret<V: Vault>(_: &V, _: SecretPurpose) -> Result<SecretRef> {
    Err(Failure::Unsupported)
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
