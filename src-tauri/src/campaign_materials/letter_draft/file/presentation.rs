//! One live, process-local file presentation for the selected applicant's actual
//! native view. Persistent file requests never contain its short-lived token.
use super::{presentation_custody::PhysicalCustody, *};
use std::{
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ActiveView {
    pub applicant: Uuid,
    pub generation: Uuid,
    pub window: String,
    pub root: PathBuf,
    pub profile: (u64, u64),
}

struct Shown {
    token: Uuid,
    file: ReviewedFile,
    bytes: Vec<u8>,
    physical: PhysicalCustody,
    expires_at: i64,
    deadline: Instant,
}
#[derive(Default)]
struct Current {
    active: Option<ActiveView>,
    review: Option<Uuid>,
    shown: Option<Shown>,
    preclaim: Vec<FileSaveInput>,
    retired_reviews: Vec<Uuid>,
}

fn retire_review(current: &mut Current, review: Uuid) {
    if !current.retired_reviews.contains(&review) {
        if current.retired_reviews.len() < 256 {
            current.retired_reviews.push(review);
        } else {
            *current = Current::default();
        }
    }
}

pub(super) struct PresentedClaim<'a> {
    pub(super) token: Option<Uuid>,
    pub(super) file: &'a ReviewedFile,
    pub(super) request: &'a FileSaveInput,
    pub(super) continuing: bool,
}

#[derive(Default)]
pub(crate) struct Presentations {
    current: Mutex<Current>,
    #[cfg(all(test, target_os = "linux"))]
    publish_fixture: std::sync::atomic::AtomicBool,
}

impl Presentations {
    /// Called only by the native applicant/view owner. The renderer cannot
    /// establish its own active applicant or preserve a retired generation.
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn set_active(&self, active: Option<ActiveView>) -> Result<(), Error> {
        if active
            .as_ref()
            .is_some_and(|view| !valid_id(view.applicant) || !valid_id(view.generation))
        {
            return Err(Error::InvalidRequest);
        }
        let mut current = self.current.lock().map_err(|_| Error::StoreUnavailable)?;
        if current.active != active {
            *current = Current {
                active,
                ..Current::default()
            };
        }
        Ok(())
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn allow_controlled_presentation(&self) {
        self.publish_fixture
            .store(true, std::sync::atomic::Ordering::Release);
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn expire_current(&self) {
        if let Some(shown) = self.current.lock().unwrap().shown.as_mut() {
            shown.deadline = Instant::now();
        }
    }

    fn may_present(&self) -> bool {
        #[cfg(all(test, target_os = "linux"))]
        {
            self.publish_fixture
                .load(std::sync::atomic::Ordering::Acquire)
        }
        #[cfg(not(all(test, target_os = "linux")))]
        {
            false
        }
    }

    pub(crate) fn generation(&self, root: &Path, window: &str) -> Result<Option<Uuid>, Error> {
        let current = self.current.lock().map_err(|_| Error::StoreUnavailable)?;
        Ok(current
            .active
            .as_ref()
            .filter(|v| v.root == root && v.window == window)
            .map(|v| v.generation))
    }

    pub(crate) fn retire(&self, window: &str, review: Uuid) -> Result<(), Error> {
        let mut current = self.current.lock().map_err(|_| Error::StoreUnavailable)?;
        if current
            .active
            .as_ref()
            .is_some_and(|view| view.window == window)
        {
            if current.review == Some(review) {
                current.review = None;
                current.shown = None;
            }
            // Keep a denial even if native work for this Review is queued
            // or replayed after its pane has already closed.
            retire_review(&mut current, review);
        }
        Ok(())
    }

    #[cfg_attr(
        not(test),
        allow(
            dead_code,
            reason = "legacy source-only presentation entry remains available"
        )
    )]
    pub(crate) fn review(
        &self,
        root: &Path,
        window: &str,
        expected_view: Option<Uuid>,
        review: Option<Uuid>,
        input: ReviewInput,
    ) -> Result<ReviewResult, Error> {
        self.review_with_access(
            root,
            window,
            expected_view,
            review,
            input,
            OriginalAccess::plain(),
        )
    }

    pub(crate) fn review_with_access(
        &self,
        root: &Path,
        window: &str,
        expected_view: Option<Uuid>,
        review: Option<Uuid>,
        input: ReviewInput,
        access: OriginalAccess<'_>,
    ) -> Result<ReviewResult, Error> {
        access.recheck()?;
        let ticket = {
            let mut current = self.current.lock().map_err(|_| Error::StoreUnavailable)?;
            let active = current
                .active
                .as_ref()
                .filter(|v| {
                    v.window == window && v.root == root && Some(v.generation) == expected_view
                })
                .cloned();
            let new_review = review.filter(|id| {
                valid_id(*id)
                    && current.review != Some(*id)
                    && !current.retired_reviews.contains(id)
            });
            match (active, new_review) {
                (Some(view), Some(id)) if self.may_present() => {
                    if let Some(previous) = current.review {
                        retire_review(&mut current, previous);
                    }
                    if current.active.is_some() {
                        current.shown = None;
                        current.review = Some(id);
                        Some((view, id))
                    } else {
                        None
                    }
                }
                _ => None,
            }
        };
        let Some((view, generation)) = ticket else {
            return super::review_with_access(root, input, access);
        };
        // Open the observation on the original directory before resolving either
        // file. A replacement-and-restoration during the read invalidates it.
        let physical = PhysicalCustody::capture(root);
        let retained = RetainedReview::read_with_access(root, input, access)?;
        let material = retained.materials.witness();
        let docs = retained.destination;
        let (mut result, expires) = retained.qualification(root, access)?;
        if let ReviewResult::Current {
            file,
            can_save,
            presentation,
        } = &mut result
        {
            let positive = *can_save;
            *can_save = false;
            if let (true, Ok(physical), Ok(material), Ok(docs), Some(expires_at)) =
                (positive, physical, material, docs, expires)
            {
                let bytes = file.contents.document()?;
                if bytes.len() != file.byte_length
                    || format!("{:x}", Sha256::digest(&bytes)) != file.content_digest
                {
                    return Err(Error::StoreUnavailable);
                }
                let mut current = self.current.lock().map_err(|_| Error::StoreUnavailable)?;
                if current.active.as_ref() == Some(&view)
                    && current.review == Some(generation)
                    && material.0 == view.profile
                    && expires_at > crate::campaign::now()
                    && physical.verify(root, material, docs).is_ok()
                {
                    access.recheck()?;
                    let token = Uuid::new_v4();
                    current.shown = Some(Shown {
                        token,
                        file: file.as_ref().clone(),
                        bytes,
                        physical,
                        expires_at,
                        deadline: Instant::now() + Duration::from_secs(300),
                    });
                    *presentation = Some(token);
                    *can_save = true;
                }
            }
        }
        access.recheck()?;
        Ok(result)
    }

    /// The guard on the active native view remains held through admission, so
    /// a concurrent applicant change or close has a single ordering with it.
    pub(super) fn first(
        &self,
        root: &Path,
        window: &str,
        claim: PresentedClaim<'_>,
        action: impl FnOnce(
            &[u8],
            &dyn Fn(Witness, Option<Witness>) -> Result<(), Error>,
        ) -> Result<Admission, Error>,
    ) -> Result<Admission, Error> {
        let PresentedClaim {
            token,
            file,
            request,
            continuing,
        } = claim;
        let mut current = self.current.lock().map_err(|_| Error::StoreUnavailable)?;
        if !current
            .active
            .as_ref()
            .is_some_and(|view| view.root == root && view.window == window)
            || token.is_none()
            || current.shown.as_ref().map(|shown| shown.token) != token
        {
            return Err(Error::ReviewUnavailable);
        }
        let existing = current
            .preclaim
            .iter()
            .find(|saved| saved.request_id == request.request_id);
        if existing.is_some_and(|saved| saved != request) {
            return Err(Error::RequestConflict);
        }
        if continuing != existing.is_some() {
            return Err(Error::ReviewUnavailable);
        }
        let shown = current.shown.take().ok_or(Error::ReviewUnavailable)?;
        if shown.file != *file {
            return Err(Error::RequestConflict);
        }
        if !continuing {
            if current.preclaim.len() >= 16 {
                return Err(Error::ReviewUnavailable);
            }
            current.preclaim.push(request.clone());
        }
        let check = |materials, documents| {
            if shown.expires_at <= crate::campaign::now() || Instant::now() >= shown.deadline {
                return Err(Error::StaleEvidence);
            }
            shown.physical.verify(root, materials, documents)?;
            #[cfg(all(test, target_os = "linux"))]
            crate::campaign_materials::letter_draft::tests::presentation_ipc::observe_first_claim_reservation(root);
            Ok(())
        };
        let result = action(&shown.bytes, &check);
        if result.is_ok() {
            current.preclaim.retain(|saved| saved != request);
        }
        drop(current);
        result
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
