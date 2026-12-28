//! Retain the original measured bytes and native source revisions for one sender.
use super::{
    DisclosureInput, FrozenLetterRequest, Hold, ReviewedDestination,
    input_budget::{LetterCountSource, MeasuredLetterInput, check_budget},
};
use std::{num::NonZeroU64, time::Instant};

pub(crate) struct FrozenMeasuredLetter {
    request: FrozenLetterRequest,
    revisions: DisclosureInput,
    request_sha256: [u8; 32],
    count_started_at: Instant,
    count_finished_at: Instant,
    input_tokens: NonZeroU64,
}

impl FrozenMeasuredLetter {
    pub(crate) fn new(
        request: FrozenLetterRequest,
        revisions: DisclosureInput,
        destination: &ReviewedDestination,
        source: &LetterCountSource<'_>,
        measured: &MeasuredLetterInput<'_>,
    ) -> Result<Self, Hold> {
        if !request.matches_selection(&destination.model, &revisions)
            || revisions.expected_inspection != destination.inspection_id
        {
            return Err(Hold::SourceChanged);
        }
        check_budget(
            &request,
            destination,
            Some(source),
            Some(measured),
            Instant::now,
        )?;
        Ok(Self {
            request,
            revisions,
            request_sha256: measured.request_sha256,
            count_started_at: measured.started_at,
            count_finished_at: measured.finished_at,
            input_tokens: measured.input_tokens,
        })
    }

    #[cfg(test)]
    pub(crate) fn measurement(&self) -> (Instant, Instant, u64) {
        (
            self.count_started_at,
            self.count_finished_at,
            self.input_tokens.get(),
        )
    }

    pub(crate) fn body(&self) -> &[u8] {
        self.request.body()
    }

    pub(crate) fn check(
        &self,
        current_revisions: &DisclosureInput,
        approved_request_sha256: [u8; 32],
        destination: &ReviewedDestination,
        original_worker: &LetterCountSource<'_>,
        current_worker: &LetterCountSource<'_>,
    ) -> Result<(), Hold> {
        // Equal text from a different fact version, applicant, posting or selected
        // occurrence must never adopt the original measurement and approval.
        if &self.revisions != current_revisions || self.request_sha256 != approved_request_sha256 {
            return Err(Hold::SourceChanged);
        }
        let count = MeasuredLetterInput {
            source: original_worker,
            request_sha256: self.request_sha256,
            started_at: self.count_started_at,
            finished_at: self.count_finished_at,
            input_tokens: self.input_tokens,
        };
        check_budget(
            &self.request,
            destination,
            Some(current_worker),
            Some(&count),
            Instant::now,
        )?;
        Ok(())
    }
}
