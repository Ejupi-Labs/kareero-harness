use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Failure, Result, connection_setup::ConnectFailure};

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

    /// Remove an entry only where the person has to be asked nothing.
    fn remove_unasked(&self, id: &SecretRef) -> std::result::Result<(), StoreProblem> {
        self.unlock()?;
        self.remove(id).map_err(|_| StoreProblem::Locked)
    }

    /// Make sure the store is unlocked before it is written to. Where the
    /// store has an unlock window, this waits for it for a fixed time only.
    fn unlock(&self) -> std::result::Result<(), StoreProblem> {
        Ok(())
    }

    /// Whether the store can save, found out by saving a random test value and
    /// removing it, so an unlock window appears before a secret is typed.
    fn check_store(&self) -> std::result::Result<(), StoreProblem> {
        self.unlock()?;
        let id = SecretRef::fresh();
        let saved = self.put(&id, Uuid::new_v4().to_string().as_bytes());
        let removed = self.remove(&id);
        saved.and(removed).map_err(|_| StoreProblem::Locked)
    }
}

/// Why the password store cannot save, as far as Kareero can tell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StoreProblem {
    /// No password store, or no default keyring.
    Missing,
    /// It stayed locked or refused.
    Locked,
    /// It did not answer in time.
    TimedOut,
}

/// Save a new secret. A save which cannot be confirmed may still have been
/// written, so it is removed again, and a removal which fails is reported.
pub(crate) fn save_new<V: Vault>(
    vault: &V,
    id: &SecretRef,
    value: &[u8],
) -> std::result::Result<(), ConnectFailure> {
    // A store which does not unlock has had nothing written to it.
    vault.unlock().map_err(|_| ConnectFailure::NotStored)?;
    if vault.put(id, value).is_err() {
        discard(vault, id)?;
        return Err(ConnectFailure::NotStored);
    }
    Ok(())
}

/// Remove a secret which no saved connection will use. A store which stays
/// locked is left alone, so that no unlock window waits without a limit, and may
/// answer that it has no such entry although it has one.
pub(crate) fn discard<V: Vault>(
    vault: &V,
    id: &SecretRef,
) -> std::result::Result<(), ConnectFailure> {
    if vault.unlock() == Err(StoreProblem::Locked) || vault.remove(id).is_err() {
        return Err(ConnectFailure::LeftInStore);
    }
    Ok(())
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

    #[cfg(target_os = "linux")]
    fn remove_unasked(&self, id: &SecretRef) -> std::result::Result<(), StoreProblem> {
        crate::secret_service_check::remove_unasked(&self.device.service, &id.id())
    }

    #[cfg(target_os = "linux")]
    fn unlock(&self) -> std::result::Result<(), StoreProblem> {
        crate::secret_service_check::unlock(crate::secret_service_check::PROMPT_SECONDS)
    }

    #[cfg(target_os = "linux")]
    fn check_store(&self) -> std::result::Result<(), StoreProblem> {
        crate::secret_service_check::check(
            crate::secret_service_check::PROMPT_SECONDS,
            &self.device.service,
        )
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

    /// An entry which is not there counts as removed. A locked Linux store can
    /// answer that it has none although it has one, so it is unlocked first,
    /// with the same limit as before a save.
    pub fn remove(&self, id: &str) -> Result<()> {
        #[cfg(target_os = "linux")]
        crate::secret_service_check::unlock(crate::secret_service_check::PROMPT_SECONDS)
            .map_err(|_| Failure::VaultUnavailable)?;
        let _guard = self.gate.lock().map_err(|_| Failure::VaultUnavailable)?;
        match self.entry(id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(Failure::VaultUnavailable),
        }
    }
}

/// Native-only purposes. The renderer never receives the entered value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SecretPurpose {
    OpenAiApiKey,
    GoogleClientSecret,
}

/// Why an entered value cannot be used as a secret.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unusable {
    /// Empty, too long, or with a space or a character outside printable ASCII.
    Characters,
    /// A Google client ID entered where its client secret belongs.
    ClientId,
}

/// The one check of an entered secret, shared by the windows and the terminal.
pub fn usable_secret(
    purpose: SecretPurpose,
    entered: &str,
) -> std::result::Result<Zeroizing<String>, Unusable> {
    let value = entered.trim_matches(' ');
    if value.is_empty() || value.len() > 4096 || !value.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Unusable::Characters);
    }
    if purpose == SecretPurpose::GoogleClientSecret && crate::gmail::valid_client_id(value) {
        return Err(Unusable::ClientId);
    }
    Ok(Zeroizing::new(value.to_owned()))
}

/// The Windows credential window. It only asks: the caller checks and stores.
#[cfg(windows)]
pub fn prompt_windows_secret(purpose: SecretPurpose) -> Result<Zeroizing<String>> {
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
    prompt_windows_value(0, target_text, caption_text, message_text, "Secret")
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

    /// A store which counts what is asked of it and fails where it is told to.
    #[derive(Default)]
    struct Scripted {
        locked: bool,
        put_fails: bool,
        remove_fails: bool,
        calls: Mutex<Vec<&'static str>>,
    }

    impl Scripted {
        fn called(&self, call: &'static str, fails: bool) -> Result<()> {
            self.calls.lock().unwrap().push(call);
            if fails {
                Err(Failure::VaultUnavailable)
            } else {
                Ok(())
            }
        }

        fn calls(&self) -> Vec<&'static str> {
            std::mem::take(&mut *self.calls.lock().unwrap())
        }
    }

    impl Vault for Scripted {
        fn put(&self, _: &SecretRef, _: &[u8]) -> Result<()> {
            self.called("put", self.put_fails)
        }
        fn get(&self, _: &SecretRef) -> Result<Zeroizing<Vec<u8>>> {
            unreachable!()
        }
        fn remove(&self, _: &SecretRef) -> Result<()> {
            self.called("remove", self.remove_fails)
        }
        fn unlock(&self) -> std::result::Result<(), StoreProblem> {
            self.calls.lock().unwrap().push("unlock");
            if self.locked {
                Err(StoreProblem::Locked)
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn a_save_unlocks_first_and_writes_nothing_to_a_store_which_stays_locked() {
        let id = SecretRef::fresh();
        let store = Scripted::default();
        assert_eq!(save_new(&store, &id, b"synthetic"), Ok(()));
        assert_eq!(store.calls(), ["unlock", "put"]);
        let store = Scripted {
            locked: true,
            ..Default::default()
        };
        assert_eq!(
            save_new(&store, &id, b"synthetic"),
            Err(ConnectFailure::NotStored)
        );
        assert_eq!(store.calls(), ["unlock"]);
    }

    #[test]
    fn a_locked_store_is_left_alone_and_a_failed_removal_is_reported() {
        let id = SecretRef::fresh();
        let store = Scripted {
            locked: true,
            ..Default::default()
        };
        assert_eq!(discard(&store, &id), Err(ConnectFailure::LeftInStore));
        assert_eq!(store.calls(), ["unlock"]);
        for (remove_fails, saved) in [
            (false, ConnectFailure::NotStored),
            (true, ConnectFailure::LeftInStore),
        ] {
            let store = Scripted {
                put_fails: true,
                remove_fails,
                ..Default::default()
            };
            assert_eq!(save_new(&store, &id, b"synthetic"), Err(saved));
            assert_eq!(store.calls(), ["unlock", "put", "unlock", "remove"]);
        }
    }

    /// Windows and macOS use this check as it is.
    #[test]
    fn the_general_store_check_saves_and_removes_a_value() {
        let store = Scripted::default();
        assert_eq!(store.check_store(), Ok(()));
        assert_eq!(store.calls(), ["unlock", "put", "remove"]);
        for (put_fails, remove_fails) in [(true, false), (false, true)] {
            let store = Scripted {
                put_fails,
                remove_fails,
                ..Default::default()
            };
            assert_eq!(store.check_store(), Err(StoreProblem::Locked));
            assert_eq!(store.calls(), ["unlock", "put", "remove"]);
        }
    }

    /// Run only inside a private session bus with a disposable password store
    /// which stays locked.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "needs a private session bus with a disposable password store"]
    fn disposable_locked_store_removes_nothing() {
        let removed = DeviceKeychain::new("kareero.synthetic".into()).remove("synthetic");
        assert_eq!(removed, Err(Failure::VaultUnavailable));
    }

    #[test]
    fn an_entered_secret_is_trimmed_and_checked() {
        let key = SecretPurpose::OpenAiApiKey;
        let secret = SecretPurpose::GoogleClientSecret;
        let client = "synthetic.apps.googleusercontent.com";
        assert_eq!(
            &*usable_secret(key, "  synthetic-value  ").unwrap(),
            "synthetic-value"
        );
        for bad in [
            "",
            "   ",
            "synthetic value",
            "synthetic-value\n",
            "synth\u{e9}tic",
        ] {
            assert_eq!(
                usable_secret(key, bad),
                Err(Unusable::Characters),
                "{bad:?}"
            );
        }
        assert_eq!(
            usable_secret(key, &"a".repeat(4097)),
            Err(Unusable::Characters)
        );
        assert!(usable_secret(key, &"a".repeat(4096)).is_ok());
        assert_eq!(
            usable_secret(secret, &format!(" {client} ")),
            Err(Unusable::ClientId)
        );
        assert!(usable_secret(secret, "synthetic-secret").is_ok());
    }

    /// Run only inside a private session bus with a disposable password store.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "needs a private session bus with a disposable password store"]
    fn disposable_password_store_check() {
        let expected = std::env::var("KAREERO_DISPOSABLE_STORE").unwrap();
        let found = crate::secret_service_check::check(2, "kareero.synthetic");
        let found = match found {
            Ok(()) => "ready",
            Err(StoreProblem::Missing) => "missing",
            Err(StoreProblem::Locked) => "locked",
            Err(StoreProblem::TimedOut) => "timeout",
        };
        assert_eq!(found, expected);
    }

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
