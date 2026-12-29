use super::*;
use serde::Deserialize;

#[derive(Deserialize)]
struct IdentityVectors {
    version: u8,
    origins: Vec<OriginVector>,
    identities: Vec<IdentityVector>,
}

#[derive(Deserialize)]
struct OriginVector {
    input: String,
    canonical: Option<String>,
}

#[derive(Deserialize)]
struct IdentityVector {
    expected: Identity,
    observed: Identity,
    #[serde(rename = "match")]
    matches: bool,
}

fn synthetic_identity(site: &str, tenant: &str) -> Identity {
    Identity {
        origin: format!("https://{site}.example.test"),
        realm: Realm::Tenant { key: tenant.into() },
        account: "Candidate".into(),
    }
}

pub(super) fn seed_catalog(vault: &Vault, entries: usize) {
    let mut store = vault.writable().unwrap();
    for index in 0..entries {
        let mut identity = synthetic_identity("careers", "north");
        identity.account = format!("Équipe {index:03}");
        let row = Entry {
            id: fresh(),
            identity,
            revision: 1,
            enabled: true,
            policy: Policy::uniform(Decision::Manual),
            registration: RegistrationStatus::None,
            attempt_ref: None,
            slot: Some(fresh()),
            pending_slot: None,
            retired_slot: None,
            removed: false,
        };
        store.save(&row, None).unwrap();
    }
}

/// A vault write takes the catalogue's lease and drops it on return.
fn wait_for_catalogue_release(profile: &std::path::Path) {
    crate::lock_release::wait_for_lock_release(
        &profile.join("portal-credentials/credentials.lock"),
    );
}

#[test]
fn inventory_reopens_all_entries_and_resumes_after_a_removed_anchor() {
    use std::collections::BTreeSet;

    let temp = tempfile::tempdir().unwrap();
    let open = || Vault {
        profile: temp.path().to_owned(),
        keychain: DeviceKeychain::portal_credentials(),
    };
    seed_catalog(&open(), 132);
    let reopened = open();
    let mut seen = BTreeSet::new();
    let mut cursor = None;
    loop {
        let page = reopened
            .inventory(InventoryRequest {
                search: "éQUIPE".into(),
                cursor: cursor.take(),
                page_size: Some(50),
            })
            .unwrap();
        assert!(page.entries.len() <= 50);
        for row in page.entries {
            assert!(seen.insert(row.credential_ref));
        }
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen.len(), 132);
    let first = reopened
        .inventory(InventoryRequest {
            page_size: Some(2),
            ..Default::default()
        })
        .unwrap();
    let anchor = first.entries.last().unwrap();
    // The catalogue was last written while seeding it.
    wait_for_catalogue_release(temp.path());
    reopened
        .writable()
        .unwrap()
        .remove(&anchor.credential_ref)
        .unwrap();
    let cursor = first.next_cursor.unwrap();
    let next = reopened
        .inventory(InventoryRequest {
            cursor: Some(cursor.clone()),
            page_size: Some(2),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(next.entries[0].identity.account, "Équipe 002");
    for invalid in [
        InventoryRequest {
            cursor: Some(cursor),
            search: "other".into(),
            ..Default::default()
        },
        InventoryRequest {
            cursor: Some("invalid!".into()),
            ..Default::default()
        },
        InventoryRequest {
            page_size: Some(51),
            ..Default::default()
        },
    ] {
        assert!(matches!(
            reopened.inventory(invalid),
            Err(Failure::InvalidInput)
        ));
    }
}

#[test]
#[ignore = "writes only a synthetic credential to the real isolated OS store"]
fn manual_save_can_add_a_129th_account_and_read_it_after_reopen() {
    let owned = OwnedRun::new();
    let vault = owned.vault();
    seed_catalog(&vault, 128);
    let mut identity = synthetic_identity("careers", "north");
    identity.account = "New synthetic account".into();
    let row = vault
        .new_entry(
            identity.clone(),
            &fresh(),
            Policy::uniform(Decision::Manual),
            None,
            |_| generate(),
        )
        .unwrap();
    drop(vault);
    let reopened = owned.vault();
    let result = reopened
        .inventory(InventoryRequest {
            search: "new synthetic".into(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(result.entries.len(), 1);
    assert_eq!(result.entries[0].identity, identity);
    let slot = owned.entry(&row.credential_ref).slot.unwrap();
    assert_eq!(
        reopened
            .check(&row.credential_ref, row.credential_revision)
            .unwrap()
            .unwrap()
            .local_status,
        LocalStatus::Present
    );
    assert!(
        reopened
            .remove(&row.credential_ref, row.credential_revision, &fresh())
            .unwrap()
            .is_none()
    );
    assert!(entry_secret(&reopened.keychain, &slot).unwrap().is_none());
}

#[test]
fn shared_identity_vectors() {
    let contract: IdentityVectors = serde_json::from_str(include_str!(
        "../../../specs/portal-credentials/contracts/vectors/identity-v1.json"
    ))
    .unwrap();
    assert_eq!(contract.version, 1);
    for origin in contract.origins {
        let identity = Identity {
            origin: origin.input,
            realm: Realm::Single,
            account: "Candidate".into(),
        };
        assert_eq!(
            identity.canonical().ok().map(|value| value.origin),
            origin.canonical
        );
    }
    for vector in contract.identities {
        assert_eq!(
            vector.expected.canonical().unwrap() == vector.observed.canonical().unwrap(),
            vector.matches
        );
    }
}

#[test]
fn opening_settings_is_read_only() {
    let temp = tempfile::tempdir().unwrap();
    let vault = Vault {
        profile: temp.path().to_owned(),
        keychain: DeviceKeychain::portal_credentials(),
    };
    assert!(
        vault
            .inventory(InventoryRequest::default())
            .unwrap()
            .entries
            .is_empty()
    );
    assert!(!temp.path().join("portal-credentials").exists());
    assert!(matches!(
        read_policy(temp.path(), &fresh(), 1),
        Err(Failure::NotFound)
    ));
    assert!(!temp.path().join("portal-credentials").exists());
}

#[test]
fn cancelling_entry_consumes_the_prompt_without_saving_a_credential() {
    let temp = tempfile::tempdir().unwrap();
    let vault = Vault {
        profile: temp.path().to_owned(),
        keychain: DeviceKeychain::portal_credentials(),
    };
    let account = synthetic_identity("careers", "north");
    let mutation = fresh();
    let manual = Policy::uniform(Decision::Manual);
    assert!(matches!(
        vault.new_entry(account.clone(), &mutation, manual.clone(), None, |_| Err(
            Failure::Cancelled
        )),
        Err(Failure::Cancelled)
    ));
    assert!(
        vault
            .inventory(InventoryRequest::default())
            .unwrap()
            .entries
            .is_empty()
    );
    wait_for_catalogue_release(temp.path());
    assert!(matches!(
        vault.new_entry(account, &mutation, manual, None, |_| panic!(
            "cancelled prompt replayed"
        )),
        Err(Failure::Conflict)
    ));
}

pub(super) struct OwnedRun {
    root: tempfile::TempDir,
    namespace: uuid::Uuid,
}

impl OwnedRun {
    pub(super) fn new() -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
            namespace: uuid::Uuid::new_v4(),
        }
    }

    pub(super) fn vault(&self) -> Vault {
        Vault {
            profile: self.root.path().to_owned(),
            keychain: DeviceKeychain::qualification_portal_credentials(self.namespace),
        }
    }

    pub(super) fn entry(&self, reference: &str) -> Entry {
        let vault = self.vault();
        Store::open(&vault.profile, false)
            .unwrap()
            .unwrap()
            .by_id(reference)
            .unwrap()
            .unwrap()
    }
}

impl Drop for OwnedRun {
    fn drop(&mut self) {
        let vault = self.vault();
        let Ok(Some(store)) = Store::open(&vault.profile, false) else {
            return;
        };
        let mut request = InventoryRequest::default();
        while let Ok(page) = vault.inventory(request) {
            for entry in page.entries {
                let Ok(Some(row)) = store.by_id(&entry.credential_ref) else {
                    continue;
                };
                for slot in [row.slot, row.pending_slot, row.retired_slot]
                    .into_iter()
                    .flatten()
                {
                    let _ = vault.keychain.remove(&slot);
                }
            }
            let Some(cursor) = page.next_cursor else {
                break;
            };
            request = InventoryRequest {
                cursor: Some(cursor),
                ..Default::default()
            };
        }
    }
}

#[test]
#[ignore = "writes synthetic run-scoped records to the real OS credential store"]
fn owned_system_store_lifecycle_and_recovery() {
    let run = OwnedRun::new();
    let vault = run.vault();
    let identity = synthetic_identity("careers", "north");
    let canary = generate().unwrap();
    let manual_policy = Policy::uniform(Decision::Manual);
    let add_id = fresh();
    let added = vault
        .new_entry(
            identity.clone(),
            &add_id,
            manual_policy.clone(),
            None,
            |_| Ok(Zeroizing::new(canary.to_vec())),
        )
        .unwrap();
    let id = added.credential_ref;
    let original = run.entry(&id).slot.unwrap();
    let stored = entry_secret(&vault.keychain, &original).unwrap().unwrap();
    assert!(stored.as_slice() == canary.as_slice());
    assert!(matches!(
        vault.new_entry(identity.clone(), &fresh(), manual_policy, None, |_| {
            panic!("duplicate entry opened native input")
        }),
        Err(Failure::Conflict)
    ));

    let changed = vault
        .replace(&id, added.credential_revision, &fresh(), |_| generate())
        .unwrap();
    assert!(entry_secret(&vault.keychain, &original).unwrap().is_none());
    let active = run.entry(&id).slot.unwrap();
    assert_ne!(original, active);

    let disabled = vault
        .update(&id, changed.credential_revision, &fresh(), |row| {
            row.enabled = false
        })
        .unwrap();
    assert!(!disabled.enabled);
    assert!(matches!(
        read_policy(&vault.profile, &id, disabled.credential_revision),
        Err(Failure::Disabled)
    ));
    assert!(matches!(
        vault.remove(&id, added.credential_revision, &fresh()),
        Err(Failure::StaleRevision)
    ));
    let enabled = vault
        .update(&id, disabled.credential_revision, &fresh(), |row| {
            row.enabled = true
        })
        .unwrap();
    assert!(
        read_policy(&vault.profile, &id, enabled.credential_revision)
            .unwrap()
            .enabled
    );
    assert_eq!(
        vault
            .check(&id, enabled.credential_revision)
            .unwrap()
            .unwrap()
            .local_status,
        LocalStatus::Present
    );

    let attempt = fresh();
    let staged = vault
        .new_entry(
            synthetic_identity("careers", "south"),
            &fresh(),
            Policy::uniform(Decision::Review),
            Some(attempt.clone()),
            |_| generate(),
        )
        .unwrap();
    assert_eq!(staged.registration_status, RegistrationStatus::Proposed);
    let staged_row = run.entry(&staged.credential_ref);
    let slot = staged_row.slot.clone().unwrap();
    let generated = entry_secret(&vault.keychain, &slot).unwrap().unwrap();
    assert!(generated.len() >= 22);
    assert_eq!(staged_row.attempt_ref.as_deref(), Some(attempt.as_str()));
    drop(vault);

    let reopened = run.vault();
    let durable = reopened
        .check(&staged.credential_ref, staged.credential_revision)
        .unwrap()
        .unwrap();
    assert_eq!(durable.registration_status, RegistrationStatus::Proposed);
    assert_eq!(
        run.entry(&staged.credential_ref).slot.as_deref(),
        Some(slot.as_str())
    );
    let response = serde_json::to_vec(&durable).unwrap();
    let metadata = std::fs::read(
        reopened
            .profile
            .join("portal-credentials/credentials.sqlite3"),
    )
    .unwrap();
    for output in [&response, &metadata] {
        assert!(
            !output
                .windows(generated.len())
                .any(|part| part == generated.as_slice())
        );
        assert!(
            !output
                .windows(canary.len())
                .any(|part| part == canary.as_slice())
        );
    }
    assert!(
        reopened
            .remove(&id, enabled.credential_revision, &fresh())
            .unwrap()
            .is_none()
    );
    assert!(entry_secret(&reopened.keychain, &active).unwrap().is_none());
    assert!(
        reopened
            .remove(&staged.credential_ref, staged.credential_revision, &fresh())
            .unwrap()
            .is_none()
    );
    assert!(entry_secret(&reopened.keychain, &slot).unwrap().is_none());
    assert!(
        reopened
            .inventory(InventoryRequest::default())
            .unwrap()
            .entries
            .is_empty()
    );
}

#[test]
#[ignore = "writes a synthetic interrupted reservation to the real OS credential store"]
fn owned_system_store_recovers_written_slot_without_replacing_it() {
    let run = OwnedRun::new();
    let vault = run.vault();
    let identity = synthetic_identity("careers", "north");
    let mut store = vault.writable().unwrap();
    let row = Entry {
        id: fresh(),
        identity,
        revision: 1,
        enabled: true,
        policy: Policy::uniform(Decision::Review),
        registration: RegistrationStatus::Proposed,
        attempt_ref: Some(fresh()),
        slot: None,
        pending_slot: Some(fresh()),
        retired_slot: None,
        removed: false,
    };
    store.save(&row, Some(&fresh())).unwrap();
    vault
        .keychain
        .put(row.pending_slot.as_deref().unwrap(), &generate().unwrap())
        .unwrap();
    drop(store);
    drop(vault);

    let reopened = run.vault();
    assert!(
        reopened
            .inventory(InventoryRequest::default())
            .unwrap()
            .entries[0]
            .write_pending
    );
    let recovered = reopened.check(&row.id, row.revision).unwrap().unwrap();
    assert_eq!(recovered.registration_status, RegistrationStatus::Proposed);
    let exact = run.entry(&row.id);
    assert_eq!(exact.slot, row.pending_slot);
    assert_eq!(exact.attempt_ref, row.attempt_ref);
    if let Some(pending) = reopened.remove(&row.id, row.revision, &fresh()).unwrap() {
        assert_eq!(pending.local_status, LocalStatus::CleanupPending);
        assert!(
            reopened
                .check(&row.id, pending.credential_revision)
                .unwrap()
                .is_none()
        );
    }
    assert!(
        entry_secret(&reopened.keychain, exact.slot.as_deref().unwrap())
            .unwrap()
            .is_none()
    );
}
