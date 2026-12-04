use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Failure, Result};

const SERVICE: &str = "com.ejupilabs.kareero.connections";
const PORTAL_SERVICE: &str = "com.ejupilabs.kareero.portal-credentials";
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
    device: DeviceKeychain,
}

impl Default for SystemVault {
    fn default() -> Self {
        Self {
            device: DeviceKeychain::new(SERVICE.to_owned()),
        }
    }
}

impl Vault for SystemVault {
    fn put(&self, id: &SecretRef, value: &[u8]) -> Result<()> {
        self.device.put(&id.id(), value)
    }

    fn get(&self, id: &SecretRef) -> Result<Zeroizing<Vec<u8>>> {
        self.device.get(&id.id())
    }

    fn remove(&self, id: &SecretRef) -> Result<()> {
        self.device.remove(&id.id())
    }
}

/// Native OS-store primitive. Portal scope is distinct from provider references.
pub struct DeviceKeychain {
    service: String,
    gate: Mutex<()>,
}

impl DeviceKeychain {
    fn new(service: String) -> Self {
        Self {
            service,
            gate: Mutex::new(()),
        }
    }

    pub fn portal_credentials() -> Self {
        Self::new(PORTAL_SERVICE.to_owned())
    }

    #[cfg(feature = "owned-portal-keychain")]
    pub fn qualification_portal_credentials(run: Uuid) -> Self {
        Self::new(format!("{PORTAL_SERVICE}.qualification.{run}"))
    }

    fn entry(&self, id: &str) -> Result<keyring::Entry> {
        keyring::Entry::new(&self.service, id).map_err(|_| Failure::VaultUnavailable)
    }

    pub fn put(&self, id: &str, value: &[u8]) -> Result<()> {
        if value.is_empty() || value.len() > MAX_SECRET {
            return Err(Failure::InvalidInput);
        }
        let _guard = self.gate.lock().map_err(|_| Failure::VaultUnavailable)?;
        self.entry(id)?
            .set_secret(value)
            .map_err(|_| Failure::VaultUnavailable)
    }

    pub fn get(&self, id: &str) -> Result<Zeroizing<Vec<u8>>> {
        let _guard = self.gate.lock().map_err(|_| Failure::VaultUnavailable)?;
        let bytes = self.entry(id)?.get_secret().map_err(|error| match error {
            keyring::Error::NoEntry => Failure::NotConfigured,
            _ => Failure::VaultUnavailable,
        })?;
        let bytes = Zeroizing::new(bytes);
        if bytes.is_empty() || bytes.len() > MAX_SECRET {
            return Err(Failure::VaultUnavailable);
        }
        Ok(bytes)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let _guard = self.gate.lock().map_err(|_| Failure::VaultUnavailable)?;
        match self.entry(id)?.delete_credential() {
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
    let key = prompt_windows_value(0, target_text, caption_text, message_text, "Secret")?;
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Failure::InvalidInput);
    }
    let reference = SecretRef::fresh();
    vault.put(&reference, key.as_bytes())?;
    Ok(reference)
}

#[cfg(windows)]
pub fn prompt_portal_password(
    parent: isize,
    origin: &str,
    realm: &str,
    account: &str,
) -> Result<Zeroizing<String>> {
    let context = if realm.is_empty() {
        format!("Site: {origin}\nEnter the password for the account shown below.")
    } else {
        format!("Site: {origin}\nTenant: {realm}\nEnter the password for the account shown below.")
    };
    prompt_windows_value(
        parent,
        "Kareero portal password",
        "Kareero: save portal password",
        &context,
        account,
    )
}

#[cfg(windows)]
fn prompt_windows_value(
    parent: isize,
    target: &str,
    caption: &str,
    message: &str,
    account: &str,
) -> Result<Zeroizing<String>> {
    use windows_sys::Win32::Security::Credentials::{
        CREDUI_FLAGS_ALWAYS_SHOW_UI, CREDUI_FLAGS_DO_NOT_PERSIST,
        CREDUI_FLAGS_EXCLUDE_CERTIFICATES, CREDUI_FLAGS_GENERIC_CREDENTIALS,
        CREDUI_FLAGS_KEEP_USERNAME, CREDUI_INFOW, CredUIPromptForCredentialsW,
    };
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }
    if [target, caption, message, account]
        .iter()
        .any(|text| text.contains('\0'))
        || account.encode_utf16().count() > 256
    {
        return Err(Failure::InvalidInput);
    }
    let target = wide(target);
    let caption = wide(caption);
    let message = wide(message);
    let mut username = [0u16; 257];
    for (slot, unit) in username.iter_mut().zip(account.encode_utf16()) {
        *slot = unit;
    }
    let mut password = Zeroizing::new([0u16; 257]);
    let mut save = 0;
    let info = CREDUI_INFOW {
        cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
        hwndParent: parent as _,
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
    Ok(Zeroizing::new(
        String::from_utf16(&password[..len]).map_err(|_| Failure::InvalidInput)?,
    ))
}

#[cfg(not(windows))]
pub fn prompt_secret<V: Vault>(_: &V, _: SecretPurpose) -> Result<SecretRef> {
    Err(Failure::Unsupported)
}

#[cfg(unix)]
pub fn prompt_terminal_portal_password() -> Result<Zeroizing<String>> {
    use std::io::IsTerminal;

    if !std::io::stdin().is_terminal() || !std::io::stderr().is_terminal() {
        return Err(Failure::Unsupported);
    }
    rpassword::prompt_password("Portal password (input hidden): ")
        .map(Zeroizing::new)
        .map_err(|_| Failure::Unavailable)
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
