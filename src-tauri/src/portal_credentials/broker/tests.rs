use super::*;
use crate::portal_credentials::tests::OwnedRun;
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::Path;
use zeroize::Zeroizing;

#[cfg(windows)]
mod https;

fn identity() -> Identity {
    Identity {
        origin: "https://careers.example.test".into(),
        realm: Realm::Tenant {
            key: "north".into(),
        },
        account: "Candidate".into(),
    }
}

fn intent(purpose: Purpose, identity: Identity) -> Intent {
    Intent {
        attempt_ref: fresh(),
        authority_ref: fresh(),
        revision: 1,
        purpose,
        identity,
    }
}

fn session() -> Session {
    Session {
        session_id: fresh(),
        grant_revision: 1,
    }
}

fn dispatch(intent: &Intent, session: &Session) -> Dispatch {
    Dispatch {
        action_id: fresh(),
        seq: 3,
        deadline: now_ms() + 20_000,
        form: FormWitness {
            session: session.clone(),
            identity: intent.identity.clone(),
            purpose: intent.purpose,
            page_ref: fresh(),
            witness_ref: fresh(),
            form_digest: "a".repeat(64),
            destination: format!("{}/verify", intent.identity.origin),
            top_level: true,
        },
    }
}

fn broker(run: &OwnedRun) -> Broker {
    Broker {
        vault: run.vault(),
        instance: fresh(),
    }
}

struct Grant<'a> {
    intent: &'a Intent,
    operation: Operation,
    mode: Access,
    denied: bool,
}

impl Authority for Grant<'_> {
    fn with_claim<T>(
        &self,
        request: Claim<'_>,
        run: impl FnOnce(Access) -> Result<T>,
    ) -> Result<T> {
        if self.denied || request.intent != self.intent || request.operation != self.operation {
            return Err(Failure::AuthorityRequired);
        }
        if request.operation == Operation::GenerateStageAndRetain {
            assert_eq!(request.password_rule, Some(PasswordRule::DefaultStrong));
        }
        run(self.mode)
    }
}

fn grant(intent: &Intent, operation: Operation, mode: Access) -> Grant<'_> {
    Grant {
        intent,
        operation,
        mode,
        denied: false,
    }
}

#[derive(Deserialize)]
struct PasswordFrame<'a> {
    password: &'a str,
}

struct Portal<'a> {
    profile: &'a Path,
    attempt: String,
    expected: &'a [u8],
    ready: String,
    stale: bool,
    prepares: Cell<u32>,
    fills: u32,
    creates: u32,
}

impl<'a> Portal<'a> {
    fn new(profile: &'a Path, intent: &Intent, expected: &'a [u8]) -> Self {
        Self {
            profile,
            attempt: intent.attempt_ref.clone(),
            expected,
            ready: fresh(),
            stale: false,
            prepares: Cell::new(0),
            fills: 0,
            creates: 0,
        }
    }

    fn durable_claim(&self, phase: Phase) -> bool {
        Store::open(self.profile, false)
            .unwrap()
            .unwrap()
            .attempt(&self.attempt)
            .unwrap()
            .is_some_and(|attempt| attempt.phase == phase)
    }
}

impl Browser for Portal<'_> {
    fn preflight(&mut self, frame: &Preflight<'_>) -> Result<ReadyFrame> {
        let wire = serde_json::to_value(frame).unwrap();
        assert_eq!(wire["type"], "credential_preflight");
        assert!(wire.get("password").is_none());
        self.prepares.set(self.prepares.get() + 1);
        Ok(serde_json::from_value(json!({
            "type": "credential_ready", "sessionId": wire["sessionId"],
            "seq": wire["seq"], "actionId": if self.stale { json!(fresh()) } else { wire["actionId"].clone() },
            "readyRef": self.ready,
        })).unwrap())
    }

    fn fill(&mut self, frame: CredentialFrame<'_>) -> Result<FillResult> {
        assert!(self.durable_claim(Phase::FillClaimed));
        let result = json!({
            "type": "credential_result", "sessionId": frame.session().session_id,
            "seq": frame.seq(), "actionId": frame.action_id(), "outcome": "filled"
        });
        let mut bytes = Zeroizing::new(Vec::new());
        frame.write_native(&mut *bytes).unwrap();
        let size = u32::from_ne_bytes(bytes[..4].try_into().unwrap()) as usize;
        assert_eq!(size, bytes.len() - 4);
        let wire: PasswordFrame<'_> = serde_json::from_slice(&bytes[4..]).unwrap();
        assert!(wire.password.as_bytes() == self.expected);
        self.fills += 1;
        Ok(serde_json::from_value(result).unwrap())
    }

    fn activate_registration(&mut self, _: &Dispatch, attempt: &str) -> Result<Activation> {
        assert_eq!(attempt, self.attempt);
        assert!(self.durable_claim(Phase::ActivationClaimed));
        assert_eq!(self.fills, 1);
        self.creates += 1;
        Ok(Activation::Uncertain)
    }
}

#[test]
#[ignore = "uses only the run-specific real OS credential store"]
fn person_can_use_manual_policy_once_at_the_exact_form() {
    let owned = OwnedRun::new();
    let broker = broker(&owned);
    let intent = intent(Purpose::SignIn, identity());
    let password = generate().unwrap();
    let saved = broker
        .vault
        .new_entry(
            intent.identity.clone(),
            &fresh(),
            Policy::uniform(Decision::Manual),
            None,
            |_| Ok(Zeroizing::new(password.to_vec())),
        )
        .unwrap();
    let version = CredentialVersion {
        credential_ref: saved.credential_ref,
        credential_revision: saved.credential_revision,
    };
    let dispatch = dispatch(&intent, &session());
    let mut browser = Portal::new(&broker.vault.profile, &intent, &password);
    let authority = grant(&intent, Operation::FillSignIn, Access::Person);

    for mismatch in ["origin", "tenant", "account", "destination", "iframe"] {
        let mut wrong = dispatch.clone();
        match mismatch {
            "origin" => wrong.form.identity.origin = "https://other.example.test".into(),
            "tenant" => {
                wrong.form.identity.realm = Realm::Tenant {
                    key: "south".into(),
                }
            }
            "account" => wrong.form.identity.account = "candidate".into(),
            "destination" => wrong.form.destination = "https://other.example.test/sign-in".into(),
            _ => wrong.form.top_level = false,
        }
        assert!(matches!(
            broker.fill(&authority, &mut browser, &intent, &version, &wrong),
            Err(Failure::ScopeMismatch)
        ));
    }
    let mut expired = dispatch.clone();
    expired.deadline = now_ms() - 1;
    assert!(matches!(
        broker.fill(&authority, &mut browser, &intent, &version, &expired),
        Err(Failure::AuthorityExpired)
    ));
    let denied = Grant {
        denied: true,
        ..grant(&intent, Operation::FillSignIn, Access::Person)
    };
    assert!(matches!(
        broker.fill(&denied, &mut browser, &intent, &version, &dispatch),
        Err(Failure::AuthorityRequired)
    ));
    let mut stale_version = version.clone();
    stale_version.credential_revision += 1;
    assert!(matches!(
        broker.fill(&authority, &mut browser, &intent, &stale_version, &dispatch),
        Err(Failure::StaleRevision)
    ));
    assert_eq!(browser.prepares.get(), 0);
    browser.stale = true;
    assert!(matches!(
        broker.fill(&authority, &mut browser, &intent, &version, &dispatch),
        Err(Failure::StalePage)
    ));
    assert_eq!(browser.fills, 0);
    browser.stale = false;
    assert_eq!(
        broker
            .fill(&authority, &mut browser, &intent, &version, &dispatch)
            .unwrap()
            .phase,
        Phase::Filled
    );
    assert!(matches!(
        broker.fill(&authority, &mut browser, &intent, &version, &dispatch),
        Err(Failure::Conflict)
    ));
    let another = Intent {
        attempt_ref: fresh(),
        ..intent.clone()
    };
    assert!(matches!(
        broker.fill(
            &grant(&another, Operation::FillSignIn, Access::Person),
            &mut browser,
            &another,
            &version,
            &dispatch
        ),
        Err(Failure::Conflict)
    ));
    let distinct = Intent {
        attempt_ref: fresh(),
        authority_ref: fresh(),
        ..intent.clone()
    };
    let different_action = Dispatch {
        action_id: fresh(),
        ..dispatch.clone()
    };
    assert!(matches!(
        broker.fill(
            &grant(&distinct, Operation::FillSignIn, Access::Person),
            &mut browser,
            &distinct,
            &version,
            &different_action
        ),
        Err(Failure::Conflict)
    ));
    assert_eq!(browser.fills, 1);
    assert_eq!(browser.creates, 0);
    let slot = owned.entry(&version.credential_ref).slot.unwrap();
    assert!(
        broker
            .vault
            .remove(
                &version.credential_ref,
                version.credential_revision,
                &fresh()
            )
            .unwrap()
            .is_none()
    );
    assert!(
        entry_secret(&broker.vault.keychain, &slot)
            .unwrap()
            .is_none()
    );
}

#[test]
#[ignore = "uses only the run-specific real OS credential store"]
fn delegated_registration_reconciles_one_persisted_claim_and_retained_secret() {
    let owned = OwnedRun::new();
    let current = broker(&owned);
    crate::portal_credentials::tests::seed_catalog(&current.vault, 128);
    let intent = intent(Purpose::Registration, identity());
    let session = session();
    let policy = Policy::uniform(Decision::Delegable);
    let stage_auth = grant(
        &intent,
        Operation::GenerateStageAndRetain,
        Access::Delegated,
    );
    let staged = current
        .stage_registration(
            &stage_auth,
            &intent,
            &session,
            policy.clone(),
            PasswordRule::DefaultStrong,
        )
        .unwrap();
    assert_eq!(staged.phase, Phase::Proposed);
    let second_stage = current
        .stage_registration(
            &stage_auth,
            &intent,
            &session,
            policy,
            PasswordRule::DefaultStrong,
        )
        .unwrap();
    assert_eq!(second_stage.credential, staged.credential);
    let id = &staged.credential.credential_ref;
    let slot = owned.entry(id).slot.unwrap();
    let generated = entry_secret(&current.vault.keychain, &slot)
        .unwrap()
        .unwrap();
    assert_eq!(generated.len(), 26);
    let profile = current.vault.profile.clone();
    let mut browser = Portal::new(&profile, &intent, &generated);

    let fill = dispatch(&intent, &session);
    let fill_auth = grant(&intent, Operation::FillRegistration, Access::Delegated);
    assert_eq!(
        current
            .fill(&fill_auth, &mut browser, &intent, &staged.credential, &fill)
            .unwrap()
            .phase,
        Phase::Filled
    );
    let mut activate = Dispatch {
        action_id: fresh(),
        seq: fill.seq + 2,
        ..fill.clone()
    };
    activate.form.witness_ref = fresh();
    let activate_auth = grant(&intent, Operation::ActivateRegistration, Access::Delegated);
    assert_eq!(
        current
            .activate_registration(
                &activate_auth,
                &mut browser,
                &intent,
                &staged.credential,
                &activate
            )
            .unwrap()
            .phase,
        Phase::Uncertain
    );
    drop(current);

    let reopened = broker(&owned);
    assert_eq!(reopened.status(&intent).unwrap().phase, Phase::Uncertain);
    assert!(
        reopened
            .activate_registration(
                &activate_auth,
                &mut browser,
                &intent,
                &staged.credential,
                &activate
            )
            .is_err()
    );
    assert!(
        reopened
            .fill(&fill_auth, &mut browser, &intent, &staged.credential, &fill)
            .is_err()
    );
    assert_eq!(browser.creates, 1);
    let receipt_id = fresh();
    let review_id = fresh();
    let wrong = RegistrationEvidence {
        attempt_ref: fresh(),
        identity: intent.identity.clone(),
        evidence_ref: receipt_id.clone(),
    };
    let recovery_auth = grant(&intent, Operation::ReconcileRegistration, Access::Delegated);
    assert!(matches!(
        reopened.reconcile_registration(&recovery_auth, &intent, &review_id, wrong),
        Err(Failure::ScopeMismatch)
    ));
    let receipt = RegistrationEvidence {
        attempt_ref: intent.attempt_ref.clone(),
        identity: intent.identity.clone(),
        evidence_ref: receipt_id,
    };
    assert_eq!(
        reopened
            .reconcile_registration(&recovery_auth, &intent, &review_id, receipt)
            .unwrap()
            .phase,
        Phase::Confirmed
    );
    assert_eq!(owned.entry(id).slot.as_deref(), Some(slot.as_str()));
    assert!(
        entry_secret(&reopened.vault.keychain, &slot)
            .unwrap()
            .unwrap()
            .as_slice()
            == generated.as_slice()
    );
    assert_eq!(browser.fills, 1);
    assert_eq!(browser.creates, 1);
    assert!(
        reopened
            .vault
            .remove(id, staged.credential.credential_revision, &fresh())
            .unwrap()
            .is_none()
    );
    assert!(
        entry_secret(&reopened.vault.keychain, &slot)
            .unwrap()
            .is_none()
    );
    assert_eq!(reopened.status(&intent).unwrap().phase, Phase::Confirmed);
    let second_intent = Intent {
        attempt_ref: fresh(),
        ..intent.clone()
    };
    assert!(matches!(
        reopened.stage_registration(
            &grant(
                &second_intent,
                Operation::GenerateStageAndRetain,
                Access::Delegated
            ),
            &second_intent,
            &session,
            Policy::uniform(Decision::Delegable),
            PasswordRule::DefaultStrong
        ),
        Err(Failure::Conflict)
    ));
}

#[test]
fn shared_wire_vectors_are_closed() {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../specs/portal-credentials/contracts/vectors/credential-broker-v1.json"
    ))
    .unwrap();
    let mut wire = vectors["wire"].as_array().unwrap().clone();
    assert!(wire.iter().all(|frame| frame.get("password").is_none()));
    let ready: ReadyFrame = serde_json::from_value(wire.remove(0)).unwrap();
    let intent = intent(Purpose::Registration, identity());
    let mut command = dispatch(
        &intent,
        &Session {
            session_id: "74ea07d9-9543-43ae-8c4f-b1f7aaacea46".into(),
            grant_revision: 1,
        },
    );
    command.action_id = "31fa5b7d-c5b9-4cca-86f8-e3dbc3d76aca".into();
    assert!(ready.checked_ref(&command).is_ok());
    let filled: FillResult = serde_json::from_value(wire.remove(0)).unwrap();
    let checkpoint: FillResult = serde_json::from_value(wire.remove(0)).unwrap();
    assert_eq!(
        filled.checked_outcome(&command).unwrap(),
        (FillOutcome::Filled, None)
    );
    assert_eq!(
        checkpoint.checked_outcome(&command).unwrap(),
        (FillOutcome::AwaitingPerson, Some(FillRefusal::Mfa))
    );
    command.seq += 1;
    assert!(matches!(
        ready.checked_ref(&command),
        Err(Failure::StalePage)
    ));
    assert!(matches!(
        filled.checked_outcome(&command),
        Err(Failure::Uncertain)
    ));
}
