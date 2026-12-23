//! Advisory eligibility and bounded current-applicant writing visits.
use super::super::writing_command::WritingAttempt;
use super::ApplicantSetupReviews;
use crate::applicant_enrollment_bootstrap::linux::{
    Unconfirmed,
    anchor::{
        HeldWritingOwner, PendingWritingOwner, WritingAccess,
        with_protected_writing,
    },
};
use std::{path::Path, sync::Arc};
use uuid::Uuid;

#[cfg(test)]
use super::returning::read_observer::{self, Point};
#[cfg(test)]
use crate::applicant_enrollment_bootstrap::linux::anchor::read_returning;

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WritingEligibility {
    Eligible,
    Unavailable,
}

// This projection runs while the original existing-only custody is held.
// read_returning rechecks the actual roots and continuity after the callback
// and releases a value only if the final checks succeed.
#[cfg(test)]
fn project_current_writing(
    config: &Path,
    workspace: &Path,
    before_projection: impl FnOnce(),
) -> WritingEligibility {
    match read_returning(config, workspace, |snapshot| {
        before_projection();
        snapshot.original == snapshot.active
    }) {
        Ok(true) => WritingEligibility::Eligible,
        _ => WritingEligibility::Unavailable,
    }
}

#[cfg(test)]
pub(crate) fn read_current_writing_for_test(
    config: &Path,
    workspace: &Path,
    during: impl FnOnce(),
) -> WritingEligibility {
    project_current_writing(config, workspace, during)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct WritingDocument(Uuid);

impl WritingDocument {
    pub(crate) fn id(self) -> Uuid {
        self.0
    }
}

// These identities are created by the native owner, not supplied by an
// applicant, a renderer, or a historical enrollment token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct WritingVisit {
    document: WritingDocument,
    pane: Uuid,
    visit: Uuid,
}

impl WritingVisit {
    #[cfg(test)]
    pub(crate) fn fixture_id(self) -> Uuid {
        self.visit
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Phase {
    Waiting,
    Admitted,
    Completed,
    Releasing,
    Delivered,
}

struct CurrentVisit {
    identity: WritingVisit,
    phase: Phase,
}

// A pane owns only a deny-only witness from its released Open. A fresh
// one-shot visit is still required for every operation under that pane.
struct CommandPane {
    attempt: WritingAttempt,
    id: Uuid,
    authority: Option<Arc<PendingWritingOwner>>,
}

pub(super) struct WritingVisits {
    document: WritingDocument,
    current: Option<CurrentVisit>,
    latest_attempt: u64,
    pane: Option<CommandPane>,
}

impl Default for WritingVisits {
    fn default() -> Self {
        Self {
            document: WritingDocument(Uuid::new_v4()),
            current: None,
            latest_attempt: 0,
            pane: None,
        }
    }
}

impl WritingVisits {
    pub(super) fn replace_document(&mut self) {
        self.document = WritingDocument(Uuid::new_v4());
        self.current = None;
        self.latest_attempt = 0;
        self.pane = None;
    }

    #[cfg(test)]
    fn enter(&mut self, document: WritingDocument) -> Option<WritingVisit> {
        if document != self.document {
            return None;
        }
        self.pane = None;
        Some(self.start_operation(Uuid::new_v4()))
    }

    fn start_operation(&mut self, pane: Uuid) -> WritingVisit {
        let identity = WritingVisit {
            document: self.document,
            pane,
            visit: Uuid::new_v4(),
        };
        self.current = Some(CurrentVisit {
            identity,
            phase: Phase::Waiting,
        });
        identity
    }

    fn begin_pane(&mut self, document: Uuid, attempt: WritingAttempt) -> Option<WritingVisit> {
        if self.document.id() != document || attempt.sequence() <= self.latest_attempt {
            return None;
        }
        self.latest_attempt = attempt.sequence();
        let id = Uuid::new_v4();
        self.pane = Some(CommandPane {
            attempt,
            id,
            authority: None,
        });
        Some(self.start_operation(id))
    }

    fn begin_pane_operation(
        &mut self,
        document: Uuid,
        pane: Uuid,
    ) -> Option<(WritingVisit, Arc<PendingWritingOwner>)> {
        if self.document.id() != document {
            return None;
        }
        let current = self.current.as_ref()?;
        if current.identity.pane != pane || current.phase != Phase::Delivered {
            return None;
        }
        let current_pane = self.pane.as_ref().filter(|current| current.id == pane)?;
        let authority = Arc::clone(current_pane.authority.as_ref()?);
        Some((self.start_operation(pane), authority))
    }

    fn release_pane(
        &mut self,
        visit: WritingVisit,
        authority: Arc<PendingWritingOwner>,
    ) -> Option<Uuid> {
        if !self.at(visit, Phase::Delivered) {
            return None;
        }
        let pane = self.pane.as_mut().filter(|pane| pane.id == visit.pane)?;
        if pane.authority.is_some() {
            return None;
        }
        pane.authority = Some(authority);
        Some(pane.id)
    }

    fn retire_attempt(&mut self, document: Uuid, attempt: WritingAttempt) -> bool {
        if self.document.id() != document {
            return false;
        }
        // A retirement can arrive before Open is dispatched. The high water
        // mark rejects that or an older delayed attempt without a growing set
        // of cancelled tokens. It does not retire a different existing pane.
        self.latest_attempt = self.latest_attempt.max(attempt.sequence());
        if self
            .pane
            .as_ref()
            .is_some_and(|pane| pane.attempt == attempt)
        {
            self.pane = None;
            self.current = None;
        }
        true
    }

    fn retire_pane(&mut self, document: Uuid, id: Uuid) -> bool {
        if self.document.id() != document {
            return false;
        }
        if self.pane.as_ref().is_some_and(|pane| pane.id == id) {
            self.pane = None;
            self.current = None;
        }
        true
    }

    fn leave(&mut self, visit: WritingVisit) -> bool {
        if self
            .current
            .as_ref()
            .is_some_and(|current| current.identity == visit)
        {
            self.current = None;
            if self.pane.as_ref().is_some_and(|pane| pane.id == visit.pane) {
                self.pane = None;
            }
            true
        } else {
            false
        }
    }

    fn at(&self, visit: WritingVisit, phase: Phase) -> bool {
        self.current
            .as_ref()
            .is_some_and(|current| current.identity == visit && current.phase == phase)
    }

    fn advance(&mut self, visit: WritingVisit, before: Phase, after: Phase) -> bool {
        let Some(current) = &mut self.current else {
            return false;
        };
        if current.identity != visit || current.phase != before {
            return false;
        }
        current.phase = after;
        true
    }
}

// A completion is private, single-use, and carries no reusable permission
// or enrollment identity. Only the exact current visit may receive it.
#[cfg(test)]
pub(crate) struct WritingCompletion {
    visit: WritingVisit,
    outcome: WritingEligibility,
    completed: bool,
}

#[cfg(test)]
impl WritingCompletion {
    fn unavailable(visit: WritingVisit) -> Self {
        Self {
            visit,
            outcome: WritingEligibility::Unavailable,
            completed: false,
        }
    }

    #[cfg(test)]
    pub(crate) fn fixture_visit(&self) -> WritingVisit {
        self.visit
    }

    #[cfg(test)]
    pub(crate) fn fixture_outcome(&self) -> WritingEligibility {
        self.outcome
    }
}

/// A protected value stays private until a new current-owner hold establishes
/// that its original applicant and physical route still qualify for delivery.
pub(crate) struct ProtectedWritingCompletion<T> {
    visit: WritingVisit,
    pending: Option<(T, PendingWritingOwner)>,
    completed: bool,
}

#[cfg(test)]
impl<T> ProtectedWritingCompletion<T> {
    pub(crate) fn fixture_outcome(&self) -> WritingEligibility {
        if self.pending.is_some() {
            WritingEligibility::Eligible
        } else {
            WritingEligibility::Unavailable
        }
    }
}

impl ApplicantSetupReviews {
    pub(crate) fn writing_document(&self) -> Option<WritingDocument> {
        Some(self.0.lock().ok()?.writing.document)
    }

    pub(crate) fn begin_writing_pane(
        &self,
        document: Uuid,
        attempt: WritingAttempt,
    ) -> Option<WritingVisit> {
        self.0.lock().ok()?.writing.begin_pane(document, attempt)
    }

    pub(crate) fn begin_writing_pane_operation(
        &self,
        document: Uuid,
        pane: Uuid,
    ) -> Option<(WritingVisit, Arc<PendingWritingOwner>)> {
        self.0
            .lock()
            .ok()?
            .writing
            .begin_pane_operation(document, pane)
    }

    pub(crate) fn release_writing_pane(
        &self,
        visit: WritingVisit,
        authority: Arc<PendingWritingOwner>,
    ) -> Option<Uuid> {
        self.0.lock().ok()?.writing.release_pane(visit, authority)
    }

    pub(crate) fn writing_pane_operation_delivered(&self, visit: WritingVisit) -> bool {
        self.0.lock().is_ok_and(|owner| {
            owner.writing.at(visit, Phase::Delivered)
                && owner
                    .writing
                    .pane
                    .as_ref()
                    .is_some_and(|pane| pane.id == visit.pane && pane.authority.is_some())
        })
    }

    pub(crate) fn retire_writing_attempt(&self, document: Uuid, attempt: WritingAttempt) -> bool {
        self.0
            .lock()
            .is_ok_and(|mut owner| owner.writing.retire_attempt(document, attempt))
    }

    pub(crate) fn retire_writing_pane(&self, document: Uuid, pane: Uuid) -> bool {
        self.0
            .lock()
            .is_ok_and(|mut owner| owner.writing.retire_pane(document, pane))
    }

    #[cfg(test)]
    pub(crate) fn enter_writing_visit(&self, document: WritingDocument) -> Option<WritingVisit> {
        self.0.lock().ok()?.writing.enter(document)
    }

    pub(crate) fn leave_writing_visit(&self, visit: WritingVisit) -> bool {
        self.0
            .lock()
            .is_ok_and(|mut owner| owner.writing.leave(visit))
    }

    fn admit_writing_visit(&self, visit: WritingVisit) -> bool {
        // Already-retired work has no opener boundary at all.
        if !self
            .0
            .lock()
            .is_ok_and(|owner| owner.writing.at(visit, Phase::Waiting))
        {
            return false;
        }
        #[cfg(test)]
        read_observer::observe(Point::BeforeOpen);

        // Retirement uses the same mutex. A winner before admission prevents
        // opening any storage. Never hold the visit mutex over filesystem work.
        if !self.0.lock().is_ok_and(|mut owner| {
            owner
                .writing
                .advance(visit, Phase::Waiting, Phase::Admitted)
        }) {
            return false;
        }
        #[cfg(test)]
        read_observer::observe(Point::OpenCall);
        true
    }

    #[cfg(test)]
    pub(crate) fn read_writing_visit(
        &self,
        config: &Path,
        workspace: &Path,
        visit: WritingVisit,
    ) -> WritingCompletion {
        if !self.admit_writing_visit(visit) {
            return WritingCompletion::unavailable(visit);
        }
        let outcome = project_current_writing(config, workspace, || {
            #[cfg(test)]
            read_observer::observe(Point::BeforeProjection);
        });

        if !self.0.lock().is_ok_and(|mut owner| {
            owner
                .writing
                .advance(visit, Phase::Admitted, Phase::Completed)
        }) {
            return WritingCompletion::unavailable(visit);
        }
        WritingCompletion {
            visit,
            outcome,
            completed: true,
        }
    }

    #[cfg(test)]
    pub(crate) fn deliver_writing_visit(
        &self,
        completion: WritingCompletion,
    ) -> WritingEligibility {
        // This transition orders the private handoff against retirement.
        // A later mounted caller must also reject replies for a replaced
        // document or pane before displaying an otherwise valid observation.
        if completion.completed
            && self.0.lock().is_ok_and(|mut owner| {
                owner
                    .writing
                    .advance(completion.visit, Phase::Completed, Phase::Delivered)
            })
        {
            completion.outcome
        } else {
            WritingEligibility::Unavailable
        }
    }

    pub(crate) fn use_protected_writing<T>(
        &self,
        config: &Path,
        workspace: &Path,
        visit: WritingVisit,
        access: WritingAccess,
        use_original: impl FnOnce(&HeldWritingOwner<'_>) -> Result<T, Unconfirmed>,
    ) -> ProtectedWritingCompletion<T> {
        let mut completion = ProtectedWritingCompletion {
            visit,
            pending: None,
            completed: false,
        };
        if !self.admit_writing_visit(visit) {
            return completion;
        }
        let pending = with_protected_writing(config, workspace, access, |held| {
            #[cfg(test)]
            read_observer::observe(Point::BeforeProjection);
            if !self
                .0
                .lock()
                .is_ok_and(|owner| owner.writing.at(visit, Phase::Admitted))
            {
                return Err(Unconfirmed);
            }
            let value = use_original(held)?;
            Ok((value, held.pending_owner()))
        })
        .ok();
        if self.0.lock().is_ok_and(|mut owner| {
            owner
                .writing
                .advance(visit, Phase::Admitted, Phase::Completed)
        }) {
            completion.pending = pending;
            completion.completed = true;
        }
        completion
    }

    #[cfg(test)]
    pub(crate) fn deliver_protected_writing<T>(
        &self,
        config: &Path,
        workspace: &Path,
        completion: ProtectedWritingCompletion<T>,
    ) -> Option<T> {
        self.deliver_protected_writing_with(config, workspace, completion, |_, value| Ok(value))
    }

    pub(crate) fn deliver_protected_writing_with<T, R>(
        &self,
        config: &Path,
        workspace: &Path,
        completion: ProtectedWritingCompletion<T>,
        release: impl FnOnce(&HeldWritingOwner<'_>, T) -> Result<R, Unconfirmed>,
    ) -> Option<R> {
        let ProtectedWritingCompletion {
            visit,
            pending,
            completed,
        } = completion;
        // Retirement before release admission forbids even reopening the
        // settlement. The pending value contains no durable permission.
        if !completed
            || !self.0.lock().is_ok_and(|mut owner| {
                owner
                    .writing
                    .advance(visit, Phase::Completed, Phase::Releasing)
            })
        {
            return None;
        }
        let released = pending.and_then(|(value, witness)| {
            with_protected_writing(config, workspace, WritingAccess::Read, |held| {
                if !witness.matches(held) {
                    return Err(Unconfirmed);
                }
                let value = release(held, value)?;
                if !witness.matches(held) {
                    return Err(Unconfirmed);
                }
                // The current selection and writing root are held while the
                // handoff is ordered against retirement of this exact visit.
                self.0
                    .lock()
                    .is_ok_and(|mut owner| {
                        owner
                            .writing
                            .advance(visit, Phase::Releasing, Phase::Delivered)
                    })
                    .then_some(value)
                    .ok_or(Unconfirmed)
            })
            .ok()
        });
        // An unavailable or disputed outcome also consumes the release phase.
        if released.is_none()
            && let Ok(mut owner) = self.0.lock()
        {
            owner
                .writing
                .advance(visit, Phase::Releasing, Phase::Delivered);
        }
        released
    }
}
