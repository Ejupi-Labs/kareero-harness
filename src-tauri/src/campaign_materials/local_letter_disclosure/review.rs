//! Stage one passive review and release it only through the original native owners.
use super::{
    ApplicantBinding, ConsentReview, Disclosure, DisclosureInput, Hold, ReviewedDestination,
    campaign, disclose,
    input_budget::{LetterCountSource, MeasuredLetterInput, check_budget},
};
use serde::Serialize;
use std::time::Instant;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub(crate) enum ReviewHold {
    Enrollment,
    Selection,
    ModelChoice,
    ModelProof,
    Inputs,
    Capacity,
}

impl From<Hold> for ReviewHold {
    fn from(hold: Hold) -> Self {
        match hold {
            Hold::EnrollmentUnavailable => Self::Enrollment,
            Hold::ApplicantOrSelectionChanged => Self::Selection,
            Hold::ModelUnavailable => Self::ModelProof,
            Hold::InputTooLarge => Self::Capacity,
            Hold::InvalidInput
            | Hold::SourceChanged
            | Hold::SourceUnavailable
            | Hold::Vacancy(_) => Self::Inputs,
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
enum AvailableReview<'a> {
    Available { proposal: ConsentReview<'a> },
}

/// Evidence from the owners of the held profile, visit, selections and worker.
/// The physical identity is issued against the held root, independently of its path.
pub(crate) struct CurrentReview<'a> {
    pub(crate) physical_root: Uuid,
    pub(crate) visit: Uuid,
    /// A native continuity marker. The owner retires it on any recorded loss or
    /// replacement, even if the earlier applicant, sources or worker are restored.
    pub(crate) continuity: Uuid,
    pub(crate) expires_at: Instant,
    pub(crate) applicant: &'a ApplicantBinding,
    pub(crate) input: &'a DisclosureInput,
    pub(crate) destination: &'a ReviewedDestination,
    pub(crate) worker: &'a LetterCountSource<'a>,
}

/// The same owners hold the evidence through the callback and attest its
/// continuing validity by returning success. Neither a skipped callback nor
/// an error after the callback can release a result.
pub(crate) trait ReviewOwner {
    fn with_current(&mut self, review: impl FnOnce(CurrentReview<'_>)) -> Result<(), ReviewHold>;
}

#[derive(Clone, Copy)]
struct ReviewTime {
    monotonic: Instant,
    wall: i64,
}

impl ReviewTime {
    fn now() -> Self {
        Self {
            monotonic: Instant::now(),
            wall: campaign::now(),
        }
    }
}

struct FrozenReview {
    physical_root: Uuid,
    visit: Uuid,
    continuity: Uuid,
    expires_at: Instant,
    input: DisclosureInput,
    disclosure: Disclosure,
}

impl FrozenReview {
    fn check_deadlines(
        &self,
        worker: &LetterCountSource<'_>,
        now: ReviewTime,
    ) -> Result<(), ReviewHold> {
        if self.disclosure.source_expires_at <= now.wall {
            return Err(ReviewHold::Inputs);
        }
        if self.expires_at <= now.monotonic {
            return Err(ReviewHold::Selection);
        }
        check_worker(worker, &self.disclosure.destination, now.monotonic)
    }

    fn check_selection(&self, current: &CurrentReview<'_>) -> Result<(), ReviewHold> {
        if current.physical_root != self.physical_root
            || current.visit != self.visit
            || current.applicant != &self.disclosure.applicant
            || current.expires_at != self.expires_at
        {
            return Err(ReviewHold::Selection);
        }
        if current.destination != &self.disclosure.destination {
            return Err(ReviewHold::ModelProof);
        }
        if current.input != &self.input {
            return Err(ReviewHold::Inputs);
        }
        if current.continuity != self.continuity {
            return Err(ReviewHold::Selection);
        }
        Ok(())
    }

    fn check_disclosure(&self, reread: Disclosure) -> Result<(), ReviewHold> {
        let original = &self.disclosure;
        if reread.applicant != original.applicant {
            return Err(ReviewHold::Selection);
        }
        if reread.destination != original.destination {
            return Err(ReviewHold::ModelProof);
        }
        if reread.source != original.source
            || reread.source_expires_at != original.source_expires_at
            || reread.fact_versions != original.fact_versions
            || reread.literal != original.literal
            || reread.posting_span != original.posting_span
            || reread.provided_source != original.provided_source
            || reread.selected != original.selected
            || reread.request.body() != original.request.body()
        {
            return Err(ReviewHold::Inputs);
        }
        Ok(())
    }
}

fn owned_read<T>(
    owner: &mut impl ReviewOwner,
    read: impl FnOnce(CurrentReview<'_>) -> Result<T, ReviewHold>,
) -> Result<T, ReviewHold> {
    let mut verified = None;
    owner.with_current(|current| verified = Some(read(current)))?;
    verified.ok_or(ReviewHold::Selection)?
}

fn check_worker(
    worker: &LetterCountSource<'_>,
    destination: &ReviewedDestination,
    now: Instant,
) -> Result<(), ReviewHold> {
    if !worker.matches_review(destination, now) || !destination.address.ip().is_loopback() {
        return Err(ReviewHold::ModelProof);
    }
    Ok(())
}

/// Returns a closed serialized result for an isolated review. The blocking
/// count runs between held reads. The result grants no dispatch or file authority.
pub(crate) fn measured_review<'worker>(
    owner: &mut impl ReviewOwner,
    visit: Uuid,
    worker: &LetterCountSource<'_>,
    measure: impl FnOnce(&Disclosure) -> Result<MeasuredLetterInput<'worker>, Hold>,
) -> Vec<u8> {
    serialize_review(owner, visit, worker, measure, ReviewTime::now, |current| {
        disclose(
            &current.applicant.root,
            Some(current.applicant),
            Some(current.destination),
            current.input.clone(),
        )
    })
}

fn serialize_review<'worker>(
    owner: &mut impl ReviewOwner,
    visit: Uuid,
    worker: &LetterCountSource<'_>,
    measure: impl FnOnce(&Disclosure) -> Result<MeasuredLetterInput<'worker>, Hold>,
    mut now: impl FnMut() -> ReviewTime,
    mut resolve: impl FnMut(&CurrentReview<'_>) -> Result<Disclosure, Hold>,
) -> Vec<u8> {
    let result = (|| {
        let original = owned_read(owner, |current| {
            if visit.is_nil()
                || current.visit != visit
                || current.physical_root.is_nil()
                || current.continuity.is_nil()
                || current.expires_at <= now().monotonic
                || current.applicant != &current.input.expected_applicant
            {
                return Err(ReviewHold::Selection);
            }
            check_worker(current.worker, current.destination, now().monotonic)?;
            if current.worker != worker {
                return Err(ReviewHold::ModelProof);
            }
            Ok(FrozenReview {
                physical_root: current.physical_root,
                visit,
                continuity: current.continuity,
                expires_at: current.expires_at,
                input: current.input.clone(),
                disclosure: resolve(&current)?,
            })
        })?;
        let frozen_at = now();
        original.check_deadlines(worker, frozen_at)?;
        let count = measure(&original.disclosure).map_err(|_| ReviewHold::ModelProof)?;
        if count.started_at < frozen_at.monotonic {
            return Err(ReviewHold::ModelProof);
        }
        let mut recheck = |current: CurrentReview<'_>, checked_at: ReviewTime| {
            original.check_deadlines(worker, checked_at)?;
            original.check_selection(&current)?;
            if current.worker != worker {
                return Err(ReviewHold::ModelProof);
            }
            original.check_disclosure(resolve(&current)?)?;
            check_budget(
                &original.disclosure.request,
                &original.disclosure.destination,
                Some(current.worker),
                Some(&count),
                || checked_at.monotonic,
            )
            .map_err(|hold| match hold {
                Hold::InputTooLarge => ReviewHold::Capacity,
                _ => ReviewHold::ModelProof,
            })?;
            Ok(())
        };
        owned_read(owner, |current| recheck(current, now()))?;
        let staged = serde_json::to_vec(&AvailableReview::Available {
            proposal: original.disclosure.consent_review(),
        })
        .map_err(|_| ReviewHold::Inputs)?;
        owned_read(owner, |current| recheck(current, now()))?;
        original.check_deadlines(worker, now())?;
        Ok(staged)
    })();
    result.unwrap_or_else(|hold| serde_json::to_vec(&hold).expect("closed letter review outcome"))
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
