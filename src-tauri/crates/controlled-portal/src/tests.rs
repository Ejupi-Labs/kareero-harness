use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

fn binding() -> Binding {
    Binding::from_approved_parts(
        &Uuid::new_v4().to_string(),
        &Uuid::new_v4().to_string(),
        &"a".repeat(64),
        &Uuid::new_v4().to_string(),
    )
    .unwrap()
}

struct TestVault {
    reads: AtomicUsize,
    locked: AtomicBool,
}

impl Vault for TestVault {
    async fn load(&self, _: &Binding, _: bool) -> Result<Secret, Failure> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if self.locked.load(Ordering::SeqCst) {
            return Err(Failure::VaultUnavailable);
        }
        Ok(Zeroizing::new([42; 32]))
    }
}

struct Receiver {
    binding: Binding,
    state: Mutex<(State, String)>,
    lost: AtomicBool,
    permits: AtomicUsize,
}

impl PortalConnection for Receiver {
    async fn authorize(&self, _: &Binding) -> Result<(), Failure> {
        self.permits
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .map(|_| ())
            .map_err(|_| Failure::ApprovalMismatch)
    }
    async fn status(&self, _: &Binding) -> Result<Status, Failure> {
        let state = self.state.lock().unwrap().0;
        Ok(Status {
            attempt_id: self.binding.attempt_id.clone(),
            preview_id: (state != State::Unregistered).then(|| self.binding.preview_id.clone()),
            payload_sha256: (state != State::Unregistered)
                .then(|| self.binding.payload_sha256.clone()),
            state,
        })
    }

    async fn enroll(&self, b: &Binding, verifier: &str) -> Result<Status, Failure> {
        assert_eq!(b, &self.binding);
        *self.state.lock().unwrap() = (State::Enrolled, verifier.to_owned());
        self.status(b).await
    }

    async fn verify(&self, b: &Binding, proof: &str) -> Result<Status, Failure> {
        {
            let mut state = self.state.lock().unwrap();
            let mut bytes = Zeroizing::new([0u8; 32]);
            for (i, dst) in bytes.iter_mut().enumerate() {
                *dst = u8::from_str_radix(&proof[2 * i..2 * i + 2], 16).unwrap();
            }
            assert!(state.1 == hex(&Sha256::digest(bytes.as_ref())));
            state.0 = State::HumanStepRequired;
        }
        if self.lost.swap(false, Ordering::SeqCst) {
            return Err(Failure::OutcomeUnknown);
        }
        self.status(b).await
    }
}

#[tokio::test]
async fn locked_and_uncertain_attempt_resumes_at_the_original_human_checkpoint() {
    let b = binding();
    let vault = TestVault {
        reads: 0.into(),
        locked: false.into(),
    };
    let receiver = Receiver {
        binding: b.clone(),
        state: Mutex::new((State::Unregistered, String::new())),
        lost: true.into(),
        permits: usize::MAX.into(),
    };
    assert_eq!(
        advance(&receiver, &vault, &b, Action::Check).await,
        Ok(State::Unregistered)
    );
    assert_eq!(
        advance(&receiver, &vault, &b, Action::Use).await,
        Ok(State::Unregistered)
    );
    assert_eq!(vault.reads.load(Ordering::SeqCst), 0);
    assert_eq!(
        advance(&receiver, &vault, &b, Action::SetUp).await,
        Ok(State::Enrolled)
    );
    vault.locked.store(true, Ordering::SeqCst);
    assert_eq!(
        advance(&receiver, &vault, &b, Action::Use).await,
        Err(Failure::VaultUnavailable)
    );
    assert_eq!(
        advance(&receiver, &vault, &b, Action::Check).await,
        Ok(State::Enrolled)
    );
    vault.locked.store(false, Ordering::SeqCst);
    assert_eq!(
        advance(&receiver, &vault, &b, Action::Use).await,
        Err(Failure::OutcomeUnknown)
    );
    assert_eq!(
        advance(&receiver, &vault, &b, Action::Check).await,
        Ok(State::HumanStepRequired)
    );
    assert_eq!(
        advance(&receiver, &vault, &b, Action::Use).await,
        Ok(State::HumanStepRequired)
    );
    vault.locked.store(true, Ordering::SeqCst);
    receiver.state.lock().unwrap().0 = State::Ready;
    assert_eq!(
        advance(&receiver, &vault, &b, Action::Use).await,
        Ok(State::Ready)
    );
    assert_eq!(vault.reads.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn a_changed_attempt_or_scope_is_rejected_before_a_credential_read() {
    let b = binding();
    let receiver = Receiver {
        binding: b.clone(),
        state: Mutex::new((State::Enrolled, String::new())),
        lost: false.into(),
        permits: usize::MAX.into(),
    };
    let vault = TestVault {
        reads: 0.into(),
        locked: false.into(),
    };
    let mut other = b.clone();
    other.payload_sha256 = "b".repeat(64);
    for different in [binding(), other] {
        assert_eq!(
            advance(&receiver, &vault, &different, Action::Use).await,
            Err(Failure::ApprovalMismatch)
        );
        assert_ne!(
            b.hash(b"proof", &[42; 32]),
            different.hash(b"proof", &[42; 32])
        );
    }
    assert_eq!(vault.reads.load(Ordering::SeqCst), 0);
    assert!(
        Binding::from_approved_parts(
            "not an ID",
            b.preview_id(),
            b.payload_sha256(),
            &b.destination_id
        )
        .is_none()
    );
}

#[tokio::test]
async fn withdrawn_approval_blocks_both_vault_admission_and_outgoing_proof() {
    let b = binding();
    for (state, action) in [
        (State::Unregistered, Action::SetUp),
        (State::Enrolled, Action::Use),
    ] {
        for permits in [0, 1] {
            let receiver = Receiver {
                binding: b.clone(),
                state: Mutex::new((state, String::new())),
                lost: false.into(),
                permits: permits.into(),
            };
            let vault = TestVault {
                reads: 0.into(),
                locked: false.into(),
            };
            assert_eq!(
                advance(&receiver, &vault, &b, action).await,
                Err(Failure::ApprovalMismatch)
            );
            assert_eq!(vault.reads.load(Ordering::SeqCst), permits);
            assert_eq!(receiver.state.lock().unwrap().0, state);
        }
    }
}
