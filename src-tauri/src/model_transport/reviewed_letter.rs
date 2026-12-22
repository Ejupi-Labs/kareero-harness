//! First possible handoff for a single privately reviewed, measured local letter.
use super::{BodyExt, Bytes, Full, LocalModel, Method, ModelServer, Request};
use crate::campaign_materials::local_letter_disclosure::{
    DisclosureInput, FrozenLetterRequest, Hold, ReviewedDestination,
    input_budget::{LetterCountSource, MeasuredLetterInput},
    reviewed_connection::FrozenMeasuredLetter,
};
use sha2::{Digest, Sha256};
use std::{
    net::{Ipv4Addr, SocketAddrV4},
    num::NonZeroU64,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::time::timeout_at;
use uuid::Uuid;

const COMPLETION_TIMEOUT: Duration = Duration::from_secs(60);
const RESPONSE_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LetterInspection {
    pub(crate) id: Uuid,
    pub(crate) client: SocketAddrV4,
    pub(crate) address: SocketAddrV4,
    pub(crate) model: LocalModel,
    pub(crate) inspected_at: Instant,
}

/// Supplied by a trusted native worker owner. The controlled owner in this
/// increment attests synthetic values. An ordinary owner must prove these
/// identities and the exclusion of live mutations before it can enable approval.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct LetterWorkerProof {
    pub(crate) inspection: LetterInspection,
    pub(crate) listener: Uuid,
    pub(crate) process_start: Uuid,
    pub(crate) executable_sha256: [u8; 32],
    pub(crate) loaded_weights_sha256: [u8; 32],
    pub(crate) template_sha256: [u8; 32],
    pub(crate) tokenizer_sha256: [u8; 32],
    pub(crate) settings_sha256: [u8; 32],
    pub(crate) context_tokens: NonZeroU64,
    pub(crate) output_tokens: u64,
    pub(crate) expires_at: Instant,
}

impl LetterWorkerProof {
    fn valid_at(&self, now: Instant) -> bool {
        !self.listener.is_nil()
            && !self.process_start.is_nil()
            && [
                self.executable_sha256,
                self.loaded_weights_sha256,
                self.template_sha256,
                self.tokenizer_sha256,
                self.settings_sha256,
            ]
            .iter()
            .all(|digest| *digest != [0; 32])
            && self.context_tokens.get() == 8192
            && self.output_tokens == 512
            && self.inspection.inspected_at <= now
            && now < self.expires_at
    }

    pub(crate) fn count_source(&self) -> LetterCountSource<'_> {
        let mut digest = Sha256::new();
        digest.update(self.inspection.id.as_bytes());
        digest.update(self.inspection.client.ip().octets());
        digest.update(self.inspection.client.port().to_be_bytes());
        digest.update(self.inspection.address.ip().octets());
        digest.update(self.inspection.address.port().to_be_bytes());
        digest.update(self.listener.as_bytes());
        digest.update(self.process_start.as_bytes());
        digest.update(self.executable_sha256);
        digest.update(self.loaded_weights_sha256);
        digest.update(self.template_sha256);
        digest.update(self.tokenizer_sha256);
        digest.update(self.settings_sha256);
        digest.update(self.context_tokens.get().to_be_bytes());
        digest.update(self.output_tokens.to_be_bytes());
        digest.update(self.inspection.model.identity.as_bytes());
        LetterCountSource {
            inspection_id: self.inspection.id,
            address: self.inspection.address,
            model: &self.inspection.model.name,
            worker_and_configuration_sha256: digest.finalize().into(),
            context_tokens: self.context_tokens,
            inspected_at: self.inspection.inspected_at,
            expires_at: self.expires_at,
        }
    }
}

/// The exact native review state. In ordinary use this would also have to be
/// associated with the durable dispatch claim made by the admission owner.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct LetterOwnerSnapshot {
    pub(crate) worker: LetterWorkerProof,
    pub(crate) revisions: DisclosureInput,
    pub(crate) request_sha256: [u8; 32],
    pub(crate) approval: Uuid,
    pub(crate) expires_at: Instant,
}

impl LetterOwnerSnapshot {
    fn valid_at(&self, now: Instant) -> bool {
        !self.approval.is_nil() && now < self.expires_at && self.worker.valid_at(now)
    }

    fn destination(&self) -> ReviewedDestination {
        let inspection = &self.worker.inspection;
        ReviewedDestination {
            address: inspection.address,
            model: inspection.model.name.clone(),
            inspection_id: inspection.id,
            receiving_program: "llama.cpp".into(),
            expires_at: self.expires_at.min(self.worker.expires_at),
        }
    }
}

struct OwnerState {
    current: LetterOwnerSnapshot,
    continuity: Uuid,
    retired: bool,
    first_handoffs: usize,
}

/// A native mutation fence for the controlled first handoff. Its in-memory
/// decision is confined to this unregistered route and does not establish a
/// durable claim or qualify an ordinary worker.
pub(crate) struct LetterHandoffOwner {
    state: Mutex<OwnerState>,
}

impl LetterHandoffOwner {
    pub(crate) fn new(current: LetterOwnerSnapshot) -> Self {
        Self {
            state: Mutex::new(OwnerState {
                current,
                continuity: Uuid::new_v4(),
                retired: false,
                first_handoffs: 0,
            }),
        }
    }

    /// Worker, source, review and approval mutations share the sender's guard.
    /// Even a change followed by restoration retires the old review.
    pub(crate) fn replace(&self, current: LetterOwnerSnapshot) {
        if let Ok(mut state) = self.state.lock() {
            state.current = current;
            state.continuity = Uuid::new_v4();
            state.retired = true;
        }
    }

    #[cfg(test)]
    fn first_handoffs(&self) -> usize {
        self.state.lock().unwrap().first_handoffs
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LetterRefusal {
    Unavailable,
    Changed,
    Expired,
    InputsChanged,
    Capacity,
}

impl From<Hold> for LetterRefusal {
    fn from(hold: Hold) -> Self {
        match hold {
            Hold::ModelUnavailable => Self::Changed,
            Hold::InputTooLarge => Self::Capacity,
            _ => Self::InputsChanged,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum LetterHandoffOutcome {
    Refused(LetterRefusal),
    Uncertain,
    /// Bounded, untrusted response envelope. It cannot grant a review or Save.
    Received(Vec<u8>),
}

/// Owns the sole ModelServer that performed the applicant-free inspection.
/// Neither this connection nor its eventual reviewed session is clonable.
pub(crate) struct LetterConnection {
    server: ModelServer,
    inspection: LetterInspection,
}

impl LetterConnection {
    pub(crate) async fn inspect(port: u16) -> Result<Self, LetterRefusal> {
        let mut server = ModelServer::new(port).map_err(|_| LetterRefusal::Unavailable)?;
        let model = server
            .inspect()
            .await
            .map_err(|_| LetterRefusal::Unavailable)?;
        let client = server.client_address.ok_or(LetterRefusal::Unavailable)?;
        let inspection = LetterInspection {
            id: Uuid::new_v4(),
            client,
            address: SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
            model,
            inspected_at: Instant::now(),
        };
        Ok(Self { server, inspection })
    }

    pub(crate) fn inspection(&self) -> &LetterInspection {
        &self.inspection
    }

    /// Consume the original inspected connection and associate the original
    /// request and count with the current controlled owner.
    pub(crate) fn review(
        self,
        owner: Arc<LetterHandoffOwner>,
        request: FrozenLetterRequest,
        revisions: DisclosureInput,
        measured: &MeasuredLetterInput<'_>,
    ) -> Result<ReviewedLetterSession, LetterRefusal> {
        let guard = owner
            .state
            .try_lock()
            .map_err(|_| LetterRefusal::Unavailable)?;
        let original = &guard.current;
        if guard.retired
            || original.worker.inspection != self.inspection
            || guard.first_handoffs != 0
        {
            return Err(LetterRefusal::Changed);
        }
        if !original.valid_at(Instant::now()) {
            return Err(LetterRefusal::Expired);
        }
        let destination = original.destination();
        let source = original.worker.count_source();
        let input = FrozenMeasuredLetter::new(request, revisions, &destination, &source, measured)?;
        input.check(
            &original.revisions,
            original.request_sha256,
            &destination,
            &source,
            &source,
        )?;
        let continuity = guard.continuity;
        let original = original.clone();
        drop(guard);
        Ok(ReviewedLetterSession {
            connection: self,
            owner,
            original,
            continuity,
            input,
        })
    }
}

pub(crate) struct ReviewedLetterSession {
    connection: LetterConnection,
    owner: Arc<LetterHandoffOwner>,
    original: LetterOwnerSnapshot,
    continuity: Uuid,
    input: FrozenMeasuredLetter,
}

impl ReviewedLetterSession {
    pub(crate) async fn complete(self) -> LetterHandoffOutcome {
        self.complete_by(Instant::now() + COMPLETION_TIMEOUT).await
    }

    async fn complete_by(self, deadline: Instant) -> LetterHandoffOutcome {
        self.complete_bound(deadline, std::future::ready(()), || Some(()), || {})
            .await
    }

    async fn complete_bound<C>(
        mut self,
        deadline: Instant,
        before_guard: impl std::future::Future<Output = ()>,
        custody_current: impl FnOnce() -> Option<C>,
        after_enqueue: impl FnOnce(),
    ) -> LetterHandoffOutcome {
        use LetterHandoffOutcome::{Received, Refused, Uncertain};
        let request = Request::builder()
            .method(Method::POST)
            .uri("/v1/chat/completions")
            .header("host", self.connection.inspection.address.to_string())
            .header("content-type", "application/json")
            .body(Full::new(Bytes::copy_from_slice(self.input.body())));
        let Ok(request) = request else {
            return Refused(LetterRefusal::Unavailable);
        };
        let Some(sender) = self.connection.server.connection.as_mut() else {
            return Refused(LetterRefusal::Unavailable);
        };
        if !matches!(
            timeout_at(deadline.into(), sender.ready()).await,
            Ok(Ok(()))
        ) {
            return Refused(LetterRefusal::Unavailable);
        }
        if timeout_at(deadline.into(), before_guard).await.is_err() {
            return Refused(LetterRefusal::Unavailable);
        }
        let response = {
            let Ok(mut guard) = self.owner.state.try_lock() else {
                return Refused(LetterRefusal::Unavailable);
            };
            if guard.retired
                || guard.first_handoffs != 0
                || guard.continuity != self.continuity
                || guard.current != self.original
                || guard.current.worker.inspection != self.connection.inspection
            {
                return Refused(LetterRefusal::Changed);
            }
            let current = &guard.current;
            let destination = current.destination();
            let original_worker = self.original.worker.count_source();
            let current_worker = current.worker.count_source();
            if let Err(hold) = self.input.check(
                &current.revisions,
                current.request_sha256,
                &destination,
                &original_worker,
                &current_worker,
            ) {
                return Refused(hold.into());
            }
            let Some(custody) = custody_current() else {
                return Refused(LetterRefusal::Unavailable);
            };
            if sender.is_closed() || !sender.is_ready() {
                return Refused(LetterRefusal::Unavailable);
            }
            let now = Instant::now();
            if now >= deadline || !current.valid_at(now) {
                return Refused(LetterRefusal::Expired);
            }
            // Hyper 1.13.0's HTTP/1 send_request calls dispatch.send synchronously.
            // Retain the native mutation guard through that exact invocation;
            // after it, even a transport error cannot prove that no bytes left.
            guard.first_handoffs += 1;
            let response = sender.send_request(request);
            drop(custody);
            drop(guard);
            response
        };
        after_enqueue();
        let exchange = async {
            let response = response.await.ok()?;
            if !response.status().is_success() {
                return None;
            }
            let mut body = response.into_body();
            let mut bytes = Vec::new();
            while let Some(frame) = body.frame().await {
                let frame = frame.ok()?;
                if let Some(chunk) = frame.data_ref() {
                    if chunk.len() > RESPONSE_BYTES - bytes.len() {
                        return None;
                    }
                    bytes.extend_from_slice(chunk);
                }
            }
            Some(bytes)
        };
        match timeout_at(deadline.into(), exchange).await {
            Ok(Some(bytes)) if Instant::now() < deadline => Received(bytes),
            _ => Uncertain,
        }
    }
}

#[cfg(test)]
#[path = "reviewed_letter_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "reviewed_letter_attempts.rs"]
mod attempts;
