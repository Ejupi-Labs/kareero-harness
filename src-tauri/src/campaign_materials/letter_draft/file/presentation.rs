//! One live, process-local file presentation for the selected applicant's actual
//! native view. Persistent file requests never contain its short-lived token.
use super::{presentation_custody::PhysicalCustody, *};
#[cfg(target_os = "linux")]
use crate::applicant_enrollment_bootstrap::linux::anchor::{HeldWritingOwner, PendingWritingOwner};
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
struct Current {
    page: Uuid,
    active: Option<ActiveView>,
    #[cfg(target_os = "linux")]
    owner: Option<PendingWritingOwner>,
    review: Option<Uuid>,
    shown: Option<Shown>,
    preclaim: Vec<FileSaveInput>,
    retired_reviews: Vec<Uuid>,
}

impl Current {
    fn for_page(page: Uuid) -> Self {
        Self {
            page,
            active: None,
            #[cfg(target_os = "linux")]
            owner: None,
            review: None,
            shown: None,
            preclaim: Vec::new(),
            retired_reviews: Vec::new(),
        }
    }

    fn clear_view(&mut self) {
        *self = Self::for_page(self.page);
    }

    fn native(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.owner.is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }

    #[cfg(target_os = "linux")]
    fn retire_lost_owner(&mut self) {
        if self
            .owner
            .as_ref()
            .is_some_and(PendingWritingOwner::continuity_lost)
        {
            self.clear_view();
        }
    }
}

impl Default for Current {
    fn default() -> Self {
        Self::for_page(Uuid::new_v4())
    }
}

fn retire_review(current: &mut Current, review: Uuid) {
    if !current.retired_reviews.contains(&review) {
        if current.retired_reviews.len() < 256 {
            current.retired_reviews.push(review);
        } else {
            current.clear_view();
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
    /// Rotate on native document replacement, including a reload of the same URL.
    pub(crate) fn page_replaced(&self) {
        if let Ok(mut current) = self.current.lock() {
            *current = Current::default();
        }
    }

    /// Capture before queuing protected native work for this document.
    pub(crate) fn page(&self) -> Result<Uuid, Error> {
        Ok(self
            .current
            .lock()
            .map_err(|_| Error::StoreUnavailable)?
            .page)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn applicant_generation(
        &self,
        root: &Path,
        window: &str,
        page: Uuid,
        owner: &HeldWritingOwner<'_>,
    ) -> Result<Option<Uuid>, Error> {
        use std::os::unix::fs::MetadataExt;

        let mut current = self.current.lock().map_err(|_| Error::StoreUnavailable)?;
        if window != "main" || current.page != page {
            return Ok(None);
        }
        current.retire_lost_owner();
        let Some(profile) = owner.profile_identity().filter(|profile| {
            root.symlink_metadata().is_ok_and(|metadata| {
                metadata.is_dir() && (metadata.dev(), metadata.ino()) == *profile
            })
        }) else {
            return Ok(None);
        };
        if let (Some(view), Some(previous)) = (&current.active, &current.owner)
            && view.root == root
            && view.window == window
            && view.profile == profile
            && view.applicant == owner.receipt.applicant_id
            && previous.matches(owner)
        {
            return Ok(Some(view.generation));
        }
        let witness = owner.pending_owner();
        if !witness.matches(owner) {
            current.retire_lost_owner();
            return Ok(None);
        }
        let generation = Uuid::new_v4();
        current.clear_view();
        current.owner = Some(witness);
        current.active = Some(ActiveView {
            applicant: owner.receipt.applicant_id,
            generation,
            window: window.to_owned(),
            root: root.to_owned(),
            profile,
        });
        Ok(Some(generation))
    }

    /// A failed old owner lookup cannot retire a replacement document or a
    /// new owner whose own continuity is still intact.
    #[cfg(target_os = "linux")]
    pub(crate) fn invalidate_owner(&self, page: Uuid) -> Result<(), Error> {
        let mut current = self.current.lock().map_err(|_| Error::StoreUnavailable)?;
        if current.page == page {
            current.retire_lost_owner();
        }
        Ok(())
    }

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
        if current.active != active || current.native() {
            current.clear_view();
            current.active = active;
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

    fn authorized(&self, current: &Current, access: OriginalAccess<'_>) -> bool {
        #[cfg(target_os = "linux")]
        if let Some(owner) = &current.owner {
            return access.matches_applicant(owner);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (current, access);
        self.may_present()
    }

    pub(crate) fn generation(&self, root: &Path, window: &str) -> Result<Option<Uuid>, Error> {
        let current = self.current.lock().map_err(|_| Error::StoreUnavailable)?;
        Ok(current
            .active
            .as_ref()
            .filter(|v| !current.native() && v.root == root && v.window == window)
            .map(|v| v.generation))
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn retire(&self, window: &str, review: Uuid) -> Result<(), Error> {
        self.retire_for_page(window, self.page()?, review)
    }

    pub(crate) fn retire_for_page(
        &self,
        window: &str,
        page: Uuid,
        review: Uuid,
    ) -> Result<(), Error> {
        let mut current = self.current.lock().map_err(|_| Error::StoreUnavailable)?;
        if current.page == page
            && current
                .active
                .as_ref()
                .is_some_and(|view| view.window == window)
        {
            if current.review == Some(review) {
                current.review = None;
                current.shown = None;
                if current.native() {
                    // Closing this active editor retires its generation as
                    // well as its token. Keep the review denial on this page.
                    current.preclaim.clear();
                    if let Some(view) = current.active.as_mut() {
                        view.generation = Uuid::new_v4();
                    }
                }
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
                (Some(view), Some(id)) if self.authorized(&current, access) => {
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
                (Some(_), Some(_)) => {
                    #[cfg(target_os = "linux")]
                    current.retire_lost_owner();
                    None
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
                #[cfg(target_os = "linux")]
                if current.active.as_ref() == Some(&view) {
                    current.retire_lost_owner();
                }
                if current.active.as_ref() == Some(&view)
                    && current.review == Some(generation)
                    && material.0 == view.profile
                    && expires_at > crate::campaign::now()
                    && physical.verify(root, material, docs).is_ok()
                    && (!current.native() || file.contents.local_letter.is_some())
                    && self.authorized(&current, access)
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
        access: OriginalAccess<'_>,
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
        if (current.native() && file.contents.local_letter.is_none())
            || !self.authorized(&current, access)
        {
            #[cfg(target_os = "linux")]
            current.retire_lost_owner();
            return Err(Error::ReviewUnavailable);
        }
        access.recheck()?;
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
            if !self.authorized(&current, access) {
                return Err(Error::ReviewUnavailable);
            }
            access.recheck()?;
            Ok(())
        };
        let result = action(&shown.bytes, &check);
        if result.is_ok() {
            current.preclaim.retain(|saved| saved != request);
        }
        #[cfg(target_os = "linux")]
        current.retire_lost_owner();
        drop(current);
        result
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
