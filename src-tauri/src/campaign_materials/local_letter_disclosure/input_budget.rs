//! Check the exact disclosed request against a private, worker-bound token count.
use super::{
    ConsentReview, Disclosure, Hold, ReviewedDestination,
    generation_request::{FrozenLetterRequest, RESERVED_OUTPUT_TOKENS},
};
use sha2::{Digest, Sha256};
use std::{net::SocketAddrV4, num::NonZeroU64, time::Instant};
use uuid::Uuid;

/// The inspection owner must attest the original live process, listener, client
/// connection, loaded weights, executable, tokenizer, template and settings.
/// The fingerprint covers those identities, including the connection incarnation.
/// An address or a model name alone cannot supply this value.
#[derive(PartialEq, Eq)]
pub(crate) struct LetterCountSource<'a> {
    pub inspection_id: Uuid,
    pub address: SocketAddrV4,
    pub model: &'a str,
    pub worker_and_configuration_sha256: [u8; 32],
    pub context_tokens: NonZeroU64,
    pub inspected_at: Instant,
    pub expires_at: Instant,
}

impl LetterCountSource<'_> {
    pub(super) fn valid_at(&self, now: Instant) -> bool {
        self.worker_and_configuration_sha256 != [0; 32]
            && !self.inspection_id.is_nil()
            && self.inspected_at <= now
            && now < self.expires_at
    }

    pub(super) fn matches_review(&self, destination: &ReviewedDestination, now: Instant) -> bool {
        self.valid_at(now)
            && self.inspection_id == destination.inspection_id
            && self.model == destination.model
            && self.address == destination.address
            && now < destination.expires_at
    }
}

/// A count of the complete rendered prompt for the exact body. Its native
/// producer must perform sizing without sending applicant text before consent.
/// Neither this record nor the current inspection is accepted from the renderer.
pub(crate) struct MeasuredLetterInput<'a> {
    pub source: &'a LetterCountSource<'a>,
    pub request_sha256: [u8; 32],
    pub started_at: Instant,
    pub finished_at: Instant,
    pub input_tokens: NonZeroU64,
}

/// A capacity result for this review. A sender must separately own consent,
/// the current applicant and a valid worker through its first handoff.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct LetterInputBudget {
    pub input_tokens: u64,
    pub reserved_output_tokens: u64,
    pub context_tokens: u64,
}

impl Disclosure {
    pub(crate) fn review_measured_input(
        &self,
        current: Option<&LetterCountSource<'_>>,
        measured: Option<&MeasuredLetterInput<'_>>,
    ) -> Result<(ConsentReview<'_>, LetterInputBudget), Hold> {
        let review = self.consent_review();
        let budget = check_budget(
            &self.request,
            &self.destination,
            current,
            measured,
            Instant::now,
        )?;
        Ok((review, budget))
    }
}

pub(super) fn check_budget(
    request: &FrozenLetterRequest,
    destination: &ReviewedDestination,
    current: Option<&LetterCountSource<'_>>,
    measured: Option<&MeasuredLetterInput<'_>>,
    current_time: impl FnOnce() -> Instant,
) -> Result<LetterInputBudget, Hold> {
    let source = current.ok_or(Hold::ModelUnavailable)?;
    let count = measured.ok_or(Hold::ModelUnavailable)?;
    let request_sha256: [u8; 32] = Sha256::digest(request.body()).into();
    let now = current_time();
    if source != count.source
        || !source.matches_review(destination, now)
        || source.inspected_at > count.started_at
        || count.started_at > count.finished_at
        || count.finished_at > now
    {
        return Err(Hold::ModelUnavailable);
    }
    if request_sha256 != count.request_sha256 {
        return Err(Hold::SourceChanged);
    }
    let input_tokens = count.input_tokens.get();
    let context_tokens = source.context_tokens.get();
    if context_tokens
        .checked_sub(input_tokens)
        .is_none_or(|remaining| remaining < RESERVED_OUTPUT_TOKENS)
    {
        return Err(Hold::InputTooLarge);
    }
    Ok(LetterInputBudget {
        input_tokens,
        reserved_output_tokens: RESERVED_OUTPUT_TOKENS,
        context_tokens,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign_materials::local_letter_disclosure::SelectedText;
    use std::time::Duration;

    fn request(employer: &str) -> FrozenLetterRequest {
        let selected = SelectedText {
            language: "fr-CH".into(),
            facts: vec!["J’ai vérifié les livraisons.".into()],
            literal: None,
            vacancy_title: "Logistique".into(),
            employer: employer.into(),
            posting_text: None,
        };
        FrozenLetterRequest::for_selected("local-model", &selected).unwrap()
    }

    fn destination(now: Instant) -> ReviewedDestination {
        ReviewedDestination {
            inspection_id: Uuid::new_v4(),
            address: "127.0.0.1:8123".parse().unwrap(),
            model: "local-model".into(),
            receiving_program: "llama.cpp".into(),
            expires_at: now + Duration::from_secs(2),
        }
    }

    fn source<'a>(target: &'a ReviewedDestination, now: Instant) -> LetterCountSource<'a> {
        LetterCountSource {
            inspection_id: target.inspection_id,
            address: target.address,
            model: &target.model,
            worker_and_configuration_sha256: [1; 32],
            context_tokens: NonZeroU64::new(8192).unwrap(),
            inspected_at: now - Duration::from_secs(1),
            expires_at: target.expires_at,
        }
    }

    fn measured<'a>(
        source: &'a LetterCountSource<'a>,
        request: &FrozenLetterRequest,
        now: Instant,
        tokens: u64,
    ) -> MeasuredLetterInput<'a> {
        MeasuredLetterInput {
            source,
            request_sha256: Sha256::digest(request.body()).into(),
            started_at: now - Duration::from_millis(5),
            finished_at: now,
            input_tokens: NonZeroU64::new(tokens).unwrap(),
        }
    }

    #[test]
    fn exact_request_reserves_the_full_output_even_at_the_last_context_token() {
        let now = Instant::now();
        let target = destination(now);
        let source = source(&target, now);
        let request = request("Example A");
        for (tokens, fits) in [
            (7680, true),
            (7681, false),
            (8192, false),
            (u64::MAX, false),
        ] {
            let count = measured(&source, &request, now, tokens);
            let budget = check_budget(&request, &target, Some(&source), Some(&count), || now);
            if fits {
                assert_eq!(
                    budget,
                    Ok(LetterInputBudget {
                        input_tokens: tokens,
                        reserved_output_tokens: 512,
                        context_tokens: 8192,
                    })
                );
            } else {
                assert_eq!(budget, Err(Hold::InputTooLarge));
            }
        }
    }

    #[test]
    fn equal_length_substitution_closed_worker_and_changed_inspection_cannot_reuse_a_count() {
        let now = Instant::now();
        let target = destination(now);
        let first = source(&target, now);
        let original = request("Example A");
        let replacement = request("Example B");
        assert_eq!(original.body().len(), replacement.body().len());
        let count = measured(&first, &original, now, 12);
        assert_eq!(
            check_budget(&replacement, &target, Some(&first), Some(&count), || now),
            Err(Hold::SourceChanged)
        );
        assert_eq!(
            check_budget(&original, &target, None, Some(&count), || now),
            Err(Hold::ModelUnavailable)
        );
        assert_eq!(
            check_budget(&original, &target, Some(&first), None, || now),
            Err(Hold::ModelUnavailable)
        );
        for other in [
            LetterCountSource {
                worker_and_configuration_sha256: [2; 32],
                ..source(&target, now)
            },
            LetterCountSource {
                inspection_id: Uuid::new_v4(),
                ..source(&target, now)
            },
            LetterCountSource {
                address: "127.0.0.1:8124".parse().unwrap(),
                ..source(&target, now)
            },
            LetterCountSource {
                model: "other-model",
                ..source(&target, now)
            },
            LetterCountSource {
                context_tokens: NonZeroU64::new(2048).unwrap(),
                ..source(&target, now)
            },
        ] {
            assert_eq!(
                check_budget(&original, &target, Some(&other), Some(&count), || now),
                Err(Hold::ModelUnavailable)
            );
        }
    }

    #[test]
    fn count_and_budget_check_must_both_be_inside_the_current_inspection_and_review_deadlines() {
        let now = Instant::now();
        let target = destination(now);
        let source = source(&target, now);
        let request = request("Example A");
        for (started, finished, checked) in [
            (source.inspected_at - Duration::from_nanos(1), now, now),
            (now, now - Duration::from_nanos(1), now),
            (now, now + Duration::from_nanos(1), now),
            (now, now, source.expires_at),
        ] {
            let mut count = measured(&source, &request, now, 12);
            count.started_at = started;
            count.finished_at = finished;
            assert_eq!(
                check_budget(&request, &target, Some(&source), Some(&count), || checked),
                Err(Hold::ModelUnavailable)
            );
        }
        let mut shorter_review = target.clone();
        shorter_review.expires_at = now;
        let count = measured(&source, &request, now, 12);
        assert_eq!(
            check_budget(
                &request,
                &shorter_review,
                Some(&source),
                Some(&count),
                || now
            ),
            Err(Hold::ModelUnavailable)
        );
    }
}
