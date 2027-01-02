pub mod authority;
pub mod broker;
mod commands;
mod inventory;
mod store;
#[cfg(any(unix, test))]
pub mod terminal;
mod types;

pub(crate) use commands::*;
use inventory::InventoryRequest;
use provider_connections::{Failure as DeviceFailure, vault::DeviceKeychain};
use std::path::PathBuf;
pub(crate) use store::end_stopped_save;
use store::{Entry, Store};
use types::*;
pub use types::{
    Credential, Decision, Failure, Identity, LocalStatus, Policy, Realm, RegistrationStatus, Result,
};
use zeroize::Zeroizing;

/// Current credential metadata for the trusted runtime. This opens only the
/// local catalog in read-only mode and never constructs or probes a keychain.
pub fn read_policy(
    profile: &std::path::Path,
    reference: &str,
    expected_revision: u32,
) -> Result<Credential> {
    let store = Store::open(profile, false)?.ok_or(Failure::NotFound)?;
    let row = Vault::select(&store, reference, expected_revision)?;
    if row.removed || !row.enabled {
        return Err(Failure::Disabled);
    }
    if row.pending_slot.is_some() {
        return Err(Failure::Uncertain);
    }
    Ok(row.public(LocalStatus::Unchecked))
}

struct Vault {
    profile: PathBuf,
    keychain: DeviceKeychain,
}

fn entry_secret(keychain: &DeviceKeychain, slot: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
    id(slot)?;
    match keychain.get(slot) {
        Ok(secret) => {
            validate_secret(&secret).map_err(|_| Failure::Unavailable)?;
            Ok(Some(secret))
        }
        Err(DeviceFailure::NotConfigured) => Ok(None),
        Err(_) => Err(Failure::Unavailable),
    }
}

impl Vault {
    fn new(profile: PathBuf) -> Result<Self> {
        #[cfg(not(feature = "owned-portal-qualification"))]
        let keychain = DeviceKeychain::portal_credentials();
        #[cfg(feature = "owned-portal-qualification")]
        let keychain = {
            const PREFIX: &str = "com.ejupilabs.kareero.portal-qualification.";
            let suffix = env!("KAREERO_DESKTOP_IDENTIFIER")
                .strip_prefix(PREFIX)
                .ok_or(Failure::Unavailable)?;
            id(suffix)?;
            let run = uuid::Uuid::parse_str(suffix).map_err(|_| Failure::Unavailable)?;
            DeviceKeychain::qualification_portal_credentials(run)
        };
        Ok(Self { profile, keychain })
    }

    fn inventory(&self, request: InventoryRequest) -> Result<Inventory> {
        let page = request.validate()?;
        let mut entries = Store::open(&self.profile, false)?
            .map(|store| store.inventory(&page))
            .transpose()?
            .unwrap_or_default();
        let has_next = entries.len() > page.size as usize;
        if has_next {
            entries.pop();
        }
        let next_cursor = if has_next {
            let last = entries.last().ok_or(Failure::Unavailable)?;
            Some(page.next_cursor(last.identity.clone())?)
        } else {
            None
        };
        Ok(Inventory {
            entries: entries
                .into_iter()
                .map(|row| row.public(LocalStatus::Unchecked))
                .collect(),
            native_entry: cfg!(windows),
            local_preparation: cfg!(windows),
            terminal_entry: cfg!(unix),
            next_cursor,
        })
    }

    fn writable(&self) -> Result<Store> {
        Store::open(&self.profile, true)?.ok_or(Failure::Unavailable)
    }

    fn select(store: &Store, reference: &str, expected: u32) -> Result<Entry> {
        let entry = store.by_id(reference)?.ok_or(Failure::NotFound)?;
        if entry.revision != expected {
            return Err(Failure::StaleRevision);
        }
        Ok(entry)
    }

    fn new_entry(
        &self,
        identity: Identity,
        mutation: &str,
        policy: Policy,
        attempt: Option<String>,
        secret: impl FnOnce(&Identity) -> Result<Zeroizing<Vec<u8>>>,
    ) -> Result<Credential> {
        let identity = identity.canonical()?;
        let mut store = self.writable()?;
        store.fresh_mutation(mutation)?;
        if store.contains(&identity)? {
            return Err(Failure::Conflict);
        }
        store.take_prompt(mutation)?;
        let value = secret(&identity)?;
        let registration = if attempt.is_some() {
            RegistrationStatus::Proposed
        } else {
            RegistrationStatus::None
        };
        let row = Entry {
            id: fresh(),
            identity,
            revision: 1,
            enabled: true,
            policy,
            registration,
            attempt_ref: attempt,
            slot: None,
            pending_slot: None,
            retired_slot: None,
            removed: false,
        };
        self.publish(&mut store, row, &value)
    }

    fn replace(
        &self,
        reference: &str,
        expected: u32,
        mutation: &str,
        secret: impl FnOnce(&Identity) -> Result<Zeroizing<Vec<u8>>>,
    ) -> Result<Credential> {
        let mut store = self.writable()?;
        store.fresh_mutation(mutation)?;
        let row = Self::select(&store, reference, expected)?;
        if row.removed
            || !matches!(
                row.registration,
                RegistrationStatus::None | RegistrationStatus::Confirmed
            )
        {
            return Err(Failure::Conflict);
        }
        if row.pending_slot.is_some() || row.retired_slot.is_some() {
            return Err(Failure::Uncertain);
        }
        store.take_prompt(mutation)?;
        let value = secret(&row.identity)?;
        self.publish(&mut store, row, &value)
    }

    fn publish(&self, store: &mut Store, mut row: Entry, password: &[u8]) -> Result<Credential> {
        validate_secret(password)?;
        let slot = fresh();
        row.pending_slot = Some(slot.clone());
        store.save(&row, None)?;
        self.write_reserved(store, &mut row, &slot, password)?;
        let _ = self.clean_retired(store, &mut row);
        Ok(row.public(LocalStatus::Present))
    }

    fn write_reserved(
        &self,
        store: &mut Store,
        row: &mut Entry,
        slot: &str,
        password: &[u8],
    ) -> Result<()> {
        validate_secret(password)?;
        if row.pending_slot.as_deref() != Some(slot) {
            return Err(Failure::Conflict);
        }
        self.keychain
            .put(slot, password)
            .map_err(|_| Failure::Uncertain)?;
        let written = entry_secret(&self.keychain, slot).map_err(|_| Failure::Uncertain)?;
        if written
            .as_deref()
            .is_none_or(|value| value.as_slice() != password)
        {
            return Err(Failure::Uncertain);
        }
        self.promote(store, row).map_err(|_| Failure::Uncertain)
    }

    fn promote(&self, store: &mut Store, row: &mut Entry) -> Result<()> {
        let slot = row.pending_slot.take().ok_or(Failure::Unavailable)?;
        row.retired_slot = row.slot.replace(slot);
        if row.retired_slot.is_some() {
            row.advance()?;
        }
        store.save(row, None)
    }

    fn clean_retired(&self, store: &mut Store, row: &mut Entry) -> Result<()> {
        if let Some(slot) = &row.retired_slot {
            id(slot)?;
            self.keychain.remove(slot).map_err(|_| Failure::Uncertain)?;
            match self.keychain.get(slot) {
                Err(DeviceFailure::NotConfigured) => (),
                _ => return Err(Failure::Uncertain),
            }
            if !row.removed {
                let mut next = row.clone();
                next.retired_slot = None;
                store.save(&next, None)?;
                *row = next;
            }
        }
        if row.removed {
            store.remove(&row.id)?;
        }
        Ok(())
    }

    fn check(&self, reference: &str, expected: u32) -> Result<Option<Credential>> {
        let mut store = Store::open(&self.profile, true)?.ok_or(Failure::Unavailable)?;
        let mut row = Self::select(&store, reference, expected)?;
        if let Some(slot) = &row.pending_slot {
            match entry_secret(&self.keychain, slot) {
                Ok(Some(_)) => self.promote(&mut store, &mut row)?,
                Ok(None) if row.slot.is_some() => {
                    row.pending_slot = None;
                    store.save(&row, None)?;
                }
                Ok(None) => {
                    store.remove(reference)?;
                    return Ok(None);
                }
                Err(_) => return Ok(Some(row.public(LocalStatus::Unavailable))),
            }
        }
        if self.clean_retired(&mut store, &mut row).is_err() {
            return Ok(Some(row.public(LocalStatus::CleanupPending)));
        }
        if row.removed {
            return Ok(None);
        }
        let status = match row
            .slot
            .as_deref()
            .map(|slot| entry_secret(&self.keychain, slot))
            .transpose()
        {
            Ok(Some(Some(_))) => LocalStatus::Present,
            Ok(_) => LocalStatus::Missing,
            Err(_) => LocalStatus::Unavailable,
        };
        Ok(Some(row.public(status)))
    }

    fn update(
        &self,
        reference: &str,
        expected: u32,
        mutation: &str,
        change: impl FnOnce(&mut Entry),
    ) -> Result<Credential> {
        let mut store = self.writable()?;
        store.fresh_mutation(mutation)?;
        let mut row = Self::select(&store, reference, expected)?;
        if row.removed {
            return Err(Failure::NotFound);
        }
        if row.pending_slot.is_some() {
            return Err(Failure::Uncertain);
        }
        change(&mut row);
        row.advance()?;
        store.save(&row, Some(mutation))?;
        Ok(row.public(LocalStatus::Unchecked))
    }

    fn remove(&self, reference: &str, expected: u32, mutation: &str) -> Result<Option<Credential>> {
        let mut store = self.writable()?;
        store.fresh_mutation(mutation)?;
        let mut row = Self::select(&store, reference, expected)?;
        if row.pending_slot.is_some() || row.retired_slot.is_some() || row.removed {
            return Err(Failure::Uncertain);
        }
        row.removed = true;
        row.enabled = false;
        row.retired_slot = row.slot.take();
        row.advance()?;
        store.save(&row, Some(mutation))?;
        if self.clean_retired(&mut store, &mut row).is_err() {
            return Ok(Some(row.public(LocalStatus::CleanupPending)));
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests;
