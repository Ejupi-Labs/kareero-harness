//! Local-only input sizing for the fixed, verified worker configuration.
use super::{
    ConsentReview, Disclosure, Hold, ReviewedDestination,
    generation_request::FrozenLetterRequest,
    input_budget::{LetterCountSource, LetterInputBudget, MeasuredLetterInput},
};
use sha2::{Digest, Sha256};
use std::{fs::File, time::Instant};

#[cfg(target_os = "linux")]
pub(crate) fn link_available() -> bool {
    backend::link_available()
}

/// A vocabulary loaded from the original held model for this inspection.
/// The transport owner verifies the original model bytes and fixed v1 settings
/// once and keeps worker and connection custody. This counter grants no consent.
pub(crate) struct VerifiedLetterCounter<'a> {
    source: &'a LetterCountSource<'a>,
    vocabulary: backend::Vocabulary,
}

impl<'a> VerifiedLetterCounter<'a> {
    /// Call on the owner's blocking lane with the original verified descriptor
    /// and exact effective embedded template. `still_current` must recheck the
    /// retained worker and connection for the supplied source.
    pub(crate) fn open(
        source: &'a LetterCountSource<'a>,
        original_model: &File,
        effective_template: &[u8],
        mut still_current: impl FnMut(&LetterCountSource<'_>) -> bool,
    ) -> Result<Self, Hold> {
        if !source.valid_at(Instant::now()) || !still_current(source) {
            return Err(Hold::ModelUnavailable);
        }
        let vocabulary =
            backend::Vocabulary::open(original_model, effective_template, source.model)?;
        if !still_current(source) || !source.valid_at(Instant::now()) {
            return Err(Hold::ModelUnavailable);
        }
        Ok(Self { source, vocabulary })
    }

    fn measure(
        &self,
        request: &FrozenLetterRequest,
        destination: &ReviewedDestination,
        mut still_current: impl FnMut(&LetterCountSource<'_>) -> bool,
    ) -> Result<MeasuredLetterInput<'_>, Hold> {
        if !self.source.matches_review(destination, Instant::now()) || !still_current(self.source) {
            return Err(Hold::ModelUnavailable);
        }
        let body = request.body();
        let request_sha256 = Sha256::digest(body).into();
        let started_at = Instant::now();
        if !self.source.matches_review(destination, started_at) {
            return Err(Hold::ModelUnavailable);
        }
        let input_tokens = self.vocabulary.count(body)?;
        let finished_at = Instant::now();
        if !still_current(self.source) || !self.source.matches_review(destination, Instant::now()) {
            return Err(Hold::ModelUnavailable);
        }
        Ok(MeasuredLetterInput {
            source: self.source,
            request_sha256,
            started_at,
            finished_at,
            input_tokens,
        })
    }
}

impl Disclosure {
    /// Controlled native review entry for a worker with a verified local
    /// counter. No renderer-provided bytes or measurements enter this path.
    pub(crate) fn review_with_local_count(
        &self,
        counter: Option<&VerifiedLetterCounter<'_>>,
        still_current: impl FnMut(&LetterCountSource<'_>) -> bool,
    ) -> Result<(ConsentReview<'_>, LetterInputBudget), Hold> {
        let counter = counter.ok_or(Hold::ModelUnavailable)?;
        let measurement = counter.measure(&self.request, &self.destination, still_current)?;
        self.review_measured_input(Some(counter.source), Some(&measurement))
    }
}

#[cfg(all(
    kareero_local_letter_counter,
    target_os = "linux",
    target_arch = "aarch64"
))]
mod backend {
    use super::{File, Hold};
    use std::{
        ffi::{c_int, c_void},
        num::NonZeroU64,
        os::fd::AsRawFd,
        ptr::{self, NonNull},
    };

    const OK: u32 = 0;
    const INVALID_REQUEST: u32 = 1;

    unsafe extern "C" {
        fn kareero_letter_vocabulary_open_v1(
            model_fd: c_int,
            template_bytes: *const u8,
            template_size: usize,
            model_label: *const u8,
            model_label_size: usize,
            out_vocabulary: *mut *mut c_void,
        ) -> u32;
        fn kareero_letter_count_v1(
            vocabulary: *const c_void,
            request: *const u8,
            request_size: usize,
            out_tokens: *mut u32,
        ) -> u32;
        fn kareero_letter_vocabulary_close_v1(vocabulary: *mut c_void);
    }

    pub(super) fn link_available() -> bool {
        const UNAVAILABLE: u32 = 2;
        let empty = b"-";
        let mut handle = ptr::null_mut();
        let mut tokens = u32::MAX;
        // SAFETY: All inputs and outputs are local. An invalid descriptor can
        // never open a model. The ABI permits a null handle for count and close.
        unsafe {
            let opened = kareero_letter_vocabulary_open_v1(
                -1,
                empty.as_ptr(),
                empty.len(),
                empty.as_ptr(),
                empty.len(),
                &mut handle,
            );
            let counted =
                kareero_letter_count_v1(ptr::null(), empty.as_ptr(), empty.len(), &mut tokens);
            kareero_letter_vocabulary_close_v1(handle);
            opened == UNAVAILABLE && handle.is_null() && counted == UNAVAILABLE && tokens == 0
        }
    }

    pub(super) struct Vocabulary(NonNull<c_void>);

    impl Vocabulary {
        pub(super) fn open(file: &File, template: &[u8], model: &str) -> Result<Self, Hold> {
            let mut handle = ptr::null_mut();
            // SAFETY: The input slices and descriptor are held through the call.
            // The bridge returns ownership of a non-null handle on success.
            let status = unsafe {
                kareero_letter_vocabulary_open_v1(
                    file.as_raw_fd(),
                    template.as_ptr(),
                    template.len(),
                    model.as_ptr(),
                    model.len(),
                    &mut handle,
                )
            };
            match (status, NonNull::new(handle)) {
                (OK, Some(handle)) => Ok(Self(handle)),
                _ => Err(Hold::ModelUnavailable),
            }
        }

        pub(super) fn count(&self, request: &[u8]) -> Result<NonZeroU64, Hold> {
            let mut tokens = 0;
            // SAFETY: The owned vocabulary and borrowed request remain valid
            // through this call, and only the bridge writes the local output.
            let status = unsafe {
                kareero_letter_count_v1(
                    self.0.as_ptr(),
                    request.as_ptr(),
                    request.len(),
                    &mut tokens,
                )
            };
            match status {
                OK => NonZeroU64::new(u64::from(tokens)).ok_or(Hold::ModelUnavailable),
                INVALID_REQUEST => Err(Hold::InvalidInput),
                _ => Err(Hold::ModelUnavailable),
            }
        }
    }

    impl Drop for Vocabulary {
        fn drop(&mut self) {
            // SAFETY: This is the single owning handle with no live borrow.
            unsafe { kareero_letter_vocabulary_close_v1(self.0.as_ptr()) }
        }
    }
}

#[cfg(not(all(
    kareero_local_letter_counter,
    target_os = "linux",
    target_arch = "aarch64"
)))]
mod backend {
    use super::{File, Hold};
    use std::num::NonZeroU64;

    #[cfg(target_os = "linux")]
    pub(super) fn link_available() -> bool {
        false
    }

    pub(super) struct Vocabulary;

    impl Vocabulary {
        pub(super) fn open(_: &File, _: &[u8], _: &str) -> Result<Self, Hold> {
            Err(Hold::ModelUnavailable)
        }

        pub(super) fn count(&self, _: &[u8]) -> Result<NonZeroU64, Hold> {
            Err(Hold::ModelUnavailable)
        }
    }
}

#[cfg(all(
    test,
    not(all(
        kareero_local_letter_counter,
        target_os = "linux",
        target_arch = "aarch64"
    ))
))]
mod tests {
    use super::*;
    use std::{num::NonZeroU64, time::Duration};
    use uuid::Uuid;

    #[test]
    fn an_unlinked_or_unsupported_build_holds_a_current_inspection() {
        #[cfg(target_os = "linux")]
        assert!(!link_available());
        let now = Instant::now();
        let source = LetterCountSource {
            inspection_id: Uuid::new_v4(),
            address: "127.0.0.1:8123".parse().unwrap(),
            model: "local-model",
            worker_and_configuration_sha256: [1; 32],
            context_tokens: NonZeroU64::new(8192).unwrap(),
            inspected_at: now,
            expires_at: now + Duration::from_secs(30),
        };
        let probe = File::open(std::env::current_exe().unwrap()).unwrap();
        let mut checked = false;
        let result = VerifiedLetterCounter::open(&source, &probe, b"template", |_| {
            checked = true;
            true
        });
        assert!(checked);
        assert!(matches!(result, Err(Hold::ModelUnavailable)));
    }
}
