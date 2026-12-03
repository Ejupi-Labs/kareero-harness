use super::{Binding, Failure, Secret, SystemVault, Vault, hex};
use std::{ptr, slice};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_NOT_FOUND, GetLastError, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0,
    },
    Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW, CredWriteW,
    },
    System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
};
use zeroize::Zeroize;

struct Slot {
    name: Vec<u16>,
    mutex: HANDLE,
}

impl Slot {
    fn lock(binding: &Binding) -> Result<Self, Failure> {
        let id = hex(&binding.hash(b"Kareero controlled portal credential slot v1", &[]));
        let wide = |name: String| name.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let name = wide(format!("org.kareero.controlled-portal.v1/{id}"));
        let guard = wide(format!("Global\\KareeroControlledPortal-{id}"));
        // The mutex serializes create-if-absent across this user's desktop processes.
        // Neither the target name nor the mutex contains credential material.
        let mutex = unsafe { CreateMutexW(ptr::null(), 0, guard.as_ptr()) };
        if mutex.is_null() {
            return Err(Failure::VaultUnavailable);
        }
        match unsafe { WaitForSingleObject(mutex, 2_000) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self { name, mutex }),
            _ => {
                unsafe { CloseHandle(mutex) };
                Err(Failure::VaultUnavailable)
            }
        }
    }

    fn read(&self) -> Result<Secret, Failure> {
        let mut credential: *mut CREDENTIALW = ptr::null_mut();
        if unsafe { CredReadW(self.name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) } == 0 {
            return Err(if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                Failure::CredentialMissing
            } else {
                Failure::VaultUnavailable
            });
        }
        let credential = ptr::NonNull::new(credential).ok_or(Failure::VaultUnavailable)?;
        // CredReadW owns one native allocation. Copy only our generated 32-byte
        // blob; release the allocation on every successful-read path.
        let result = unsafe {
            let record = credential.as_ref();
            if record.Type != CRED_TYPE_GENERIC
                || record.CredentialBlobSize != 32
                || record.CredentialBlob.is_null()
            {
                Err(Failure::CredentialMismatch)
            } else {
                let blob = slice::from_raw_parts_mut(record.CredentialBlob, 32);
                let mut secret = Secret::default();
                secret.copy_from_slice(blob);
                blob.zeroize();
                Ok(secret)
            }
        };
        unsafe { CredFree(credential.as_ptr().cast()) };
        result
    }

    fn create(&mut self) -> Result<Secret, Failure> {
        let mut secret = Secret::default();
        getrandom::fill(secret.as_mut()).map_err(|_| Failure::VaultUnavailable)?;
        let record = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: self.name.as_mut_ptr(),
            CredentialBlobSize: 32,
            CredentialBlob: secret.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        if unsafe { CredWriteW(&record, 0) } == 0 {
            return Err(Failure::VaultUnavailable);
        }
        Ok(secret)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.mutex);
            CloseHandle(self.mutex);
        }
    }
}

impl Vault for SystemVault {
    async fn load(&self, binding: &Binding, provision: bool) -> Result<Secret, Failure> {
        let binding = binding.clone();
        tokio::task::spawn_blocking(move || load_slot(&binding, provision))
            .await
            .map_err(|_| Failure::VaultUnavailable)?
    }
}

fn load_slot(binding: &Binding, provision: bool) -> Result<Secret, Failure> {
    let mut slot = Slot::lock(binding)?;
    match slot.read() {
        Err(Failure::CredentialMissing) if provision => slot.create(),
        result => result,
    }
}

/// Created only by the explicit platform test. Generates every identity itself
/// and checks this user has no pre-existing entry before taking ownership.
#[cfg(any(test, feature = "owned-vault-test"))]
pub struct OwnedFixtureCredential(Binding);

#[cfg(any(test, feature = "owned-vault-test"))]
impl OwnedFixtureCredential {
    pub fn fresh(destination_id: &str) -> Result<Self, Failure> {
        let binding = Binding::from_approved_parts(
            &uuid::Uuid::new_v4().to_string(),
            &uuid::Uuid::new_v4().to_string(),
            &"c".repeat(64),
            destination_id,
        )
        .ok_or(Failure::ApprovalMismatch)?;
        Self::for_fresh_attempt(binding)
    }

    pub fn for_fresh_attempt(binding: Binding) -> Result<Self, Failure> {
        match load_slot(&binding, false) {
            Err(Failure::CredentialMissing) => Ok(Self(binding)),
            _ => Err(Failure::VaultUnavailable),
        }
    }

    pub fn binding(&self) -> &Binding {
        &self.0
    }

    pub fn remove_and_check(self) -> Result<(), Failure> {
        self.erase()?;
        match load_slot(&self.0, false) {
            Err(Failure::CredentialMissing) => Ok(()),
            _ => Err(Failure::VaultUnavailable),
        }
    }

    fn erase(&self) -> Result<(), Failure> {
        use windows_sys::Win32::Security::Credentials::CredDeleteW;
        let slot = Slot::lock(&self.0)?;
        if unsafe { CredDeleteW(slot.name.as_ptr(), CRED_TYPE_GENERIC, 0) } != 0
            || unsafe { GetLastError() } == ERROR_NOT_FOUND
        {
            Ok(())
        } else {
            Err(Failure::VaultUnavailable)
        }
    }
}

#[cfg(any(test, feature = "owned-vault-test"))]
impl Drop for OwnedFixtureCredential {
    fn drop(&mut self) {
        let _ = self.erase();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes one unique synthetic credential to the current user's Windows vault"]
    fn generated_owned_credential_round_trips_and_is_removed() {
        let owned = OwnedFixtureCredential::fresh(&uuid::Uuid::new_v4().to_string()).unwrap();
        let binding = owned.binding();
        let first = load_slot(binding, true).expect("create isolated controlled credential");
        let second = load_slot(binding, true).expect("reopen without replacement");
        let third = load_slot(binding, false).expect("read exact owned target");
        assert!(first.as_ref() == second.as_ref() && second.as_ref() == third.as_ref());
        owned.remove_and_check().unwrap();
    }
}
