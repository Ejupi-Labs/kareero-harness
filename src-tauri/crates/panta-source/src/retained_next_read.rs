//! Only the originally charged worker may receive a page or a failure.
//! No external operation or already decoded payload can be supplied here.
use super::retained_outcome::{Failure, followup::Observation};
use super::{ChargeProof, Continuation, History, ORIGINAL_DOMAIN, UNAVAILABLE, origin};
use crate::{
    AccessError, ProviderFailure, ReadFailure, ReadOperation, Response, RetryDelay,
    budget::retry_deadline,
};
use sha2::{Digest, Sha256};

pub(in crate::retained_search) struct AdmittedRead {
    proof: ChargeProof,
    operation: ReadOperation,
}

pub(in crate::retained_search) struct IssuedRead(AdmittedRead);

pub(in crate::retained_search) struct CompletedRead {
    proof: ChargeProof,
    observed: i64,
    data: Observation,
}

impl History<'_> {
    /// Call on the verified prefix under the original charge transaction.
    /// The caller still has to verify a single live debit on this pair.
    pub(in crate::retained_search) fn admit(
        &self,
        link: &Continuation,
    ) -> Result<AdmittedRead, AccessError> {
        self.binding(link, link.started)?;
        let operation = ReadOperation::retained_page_operation(
            self.original.brief_id,
            self.brief(),
            self.first_page(),
        )
        .ok_or(UNAVAILABLE)?;
        let proof = ChargeProof {
            store: self.original.store,
            charge: *link,
            prefix: self.original_context(ORIGINAL_DOMAIN),
        };
        let pending = AdmittedRead { proof, operation };
        pending.verify(self, link)?;
        Ok(pending)
    }
}

impl AdmittedRead {
    fn verify(&self, current: &History<'_>, charge: &Continuation) -> Result<(), AccessError> {
        let (brief, url) = self.operation.reviewed_identity();
        let operation: [u8; 32] = Sha256::digest(url.as_str().as_bytes()).into();
        if !self.proof.matches(&current.original.store, charge)
            || brief != current.original.brief_id
            || operation != charge.operation
            || current.derive(charge.consent, charge.started)? != *charge
            || origin(current.original_context(ORIGINAL_DOMAIN), charge) != charge.origin
        {
            return Err(UNAVAILABLE);
        }
        Ok(())
    }

    /// Take ownership at first poll. A missing handoff never manufactures
    /// either a poll or a withdrawal.
    pub(in crate::retained_search) fn poll(
        self,
        current: &History<'_>,
        charge: &Continuation,
    ) -> Result<IssuedRead, AccessError> {
        self.verify(current, charge)?;
        Ok(IssuedRead(self))
    }

    pub(in crate::retained_search) fn withdraw(
        self,
        observed: i64,
    ) -> Result<CompletedRead, AccessError> {
        self.complete(observed, Observation::failure(Failure::Withdrawn, None))
    }

    fn complete(self, observed: i64, data: Observation) -> Result<CompletedRead, AccessError> {
        if observed < self.proof.charge.started {
            return Err(UNAVAILABLE);
        }
        Ok(CompletedRead {
            proof: self.proof,
            observed,
            data,
        })
    }
}

impl IssuedRead {
    pub(in crate::retained_search) fn operation(&self) -> &ReadOperation {
        &self.0.operation
    }

    pub(in crate::retained_search) fn dispatched(
        self,
        observed: i64,
        failure: ReadFailure,
    ) -> Result<CompletedRead, AccessError> {
        if !matches!(
            failure,
            ReadFailure::Timeout
                | ReadFailure::NetworkUnreachable
                | ReadFailure::TransportUnavailable
        ) {
            return Err(UNAVAILABLE);
        }
        let retry_at = Some(retry_deadline(RetryDelay::Seconds(10), observed));
        self.0.complete(
            observed,
            Observation::failure(Failure::Dispatched { failure, retry_at }, None),
        )
    }

    pub(in crate::retained_search) fn response(
        self,
        response: &Response<'_>,
        request_id: Option<String>,
    ) -> Result<CompletedRead, AccessError> {
        let observed = i64::try_from(
            response
                .received_at
                .unix_timestamp_nanos()
                .div_euclid(1_000_000),
        )
        .map_err(|_| UNAVAILABLE)?;
        let (brief, original) = self
            .operation()
            .retained_page_context()
            .ok_or(UNAVAILABLE)?;
        let data = match Observation::read(original, brief, response, request_id.clone()) {
            Ok(data) => data,
            Err(failure) => {
                let retry_at = match failure {
                    ProviderFailure::RateLimited(delay) | ProviderFailure::Unavailable(delay) => {
                        Some(retry_deadline(delay, observed))
                    }
                    _ => None,
                };
                Observation::failure(Failure::Response { failure, retry_at }, request_id)
            }
        };
        self.0.complete(observed, data)
    }
}

impl CompletedRead {
    /// This proof is also necessary after removal. The accounting owner must
    /// independently check the live removal fence and the surviving debit.
    pub(in crate::retained_search) fn matches(
        &self,
        store: &[u8; 32],
        charge: &Continuation,
    ) -> bool {
        self.proof.matches(store, charge)
    }

    pub(super) fn verified(
        &self,
        store: &[u8; 32],
        charge: &Continuation,
        observed: i64,
    ) -> Result<&Observation, AccessError> {
        if self.observed != observed || !self.matches(store, charge) {
            return Err(UNAVAILABLE);
        }
        Ok(&self.data)
    }
}
