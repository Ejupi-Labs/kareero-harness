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
    assert!(vault.inventory().unwrap().entries.is_empty());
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
    assert!(vault.inventory().unwrap().entries.is_empty());
    assert!(matches!(
        vault.new_entry(account, &mutation, manual, None, |_| panic!(
            "cancelled prompt replayed"
        )),
        Err(Failure::Conflict)
    ));
}

struct OwnedRun {
    root: tempfile::TempDir,
    namespace: uuid::Uuid,
}

impl OwnedRun {
    fn new() -> Self {
        Self {
            root: tempfile::tempdir().unwrap(),
            namespace: uuid::Uuid::new_v4(),
        }
    }

    fn vault(&self) -> Vault {
        Vault {
            profile: self.root.path().to_owned(),
            keychain: DeviceKeychain::qualification_portal_credentials(self.namespace),
        }
    }

    fn entry(&self, reference: &str) -> Entry {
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
        if let Ok(Some(store)) = Store::open(&vault.profile, false)
            && let Ok(rows) = store.inventory()
        {
            for row in rows {
                for slot in [row.slot, row.pending_slot, row.retired_slot]
                    .into_iter()
                    .flatten()
                {
                    let _ = vault.keychain.remove(&slot);
                }
            }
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
    assert!(reopened.inventory().unwrap().entries.is_empty());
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
    assert!(reopened.inventory().unwrap().entries[0].write_pending);
    let recovered = reopened.check(&row.id, row.revision).unwrap().unwrap();
    assert_eq!(recovered.registration_status, RegistrationStatus::Proposed);
    let exact = run.entry(&row.id);
    assert_eq!(exact.slot, row.pending_slot);
    assert_eq!(exact.attempt_ref, row.attempt_ref);
    reopened.remove(&row.id, row.revision, &fresh()).unwrap();
    assert!(
        entry_secret(&reopened.keychain, exact.slot.as_deref().unwrap())
            .unwrap()
            .is_none()
    );
}
