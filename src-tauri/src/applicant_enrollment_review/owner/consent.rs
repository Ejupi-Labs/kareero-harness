//! The actual app's proposal owns the consent generation and proposed person.
//! Consent and the final physical readback order each individual admission.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::{
    Action, ApplicantContext, ObjectWitness, ReviewedPreparation,
    anchor::{ApplicantReviewAuthority, HeldApplicantReview},
};
use crate::applicant_enrollment_bootstrap::linux::{
    Cut, Unconfirmed,
    anchor::{
        PassiveRegistryConsent, PreparedRegistryContent, SettledNamedEnrollment, WritingAccess,
        enroll_named_registry, exclusion_store, read_named_receipt, report_store,
        report_store::experience_store,
        with_protected_writing,
        writing_store::{self, WritingStoreRequest, WritingStoreState},
    },
};
#[cfg(test)]
use crate::applicant_enrollment_bootstrap::linux::{
    PreparationStatus,
    anchor::{prepare_named_registry, writing_store::WritingStoreInitialization},
};
use crate::applicant_enrollment_bootstrap::linux::{
    ProvisionalEffect, ProvisionalEffectCustody, anchor::PublishedControl,
};
use crate::applicant_enrollment_bootstrap::linux::{
    anchor::{enrollment_directory_recorded, forget_watch_shortage, short_of_watches},
    take_lock_contention,
};
use crate::applicant_enrollment_commands::{EnrollmentReceipt, SetupRefusal};
use crate::recorded_object::RecordedObject;
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::fs::File;
use std::path::PathBuf;

use std::sync::{
    MutexGuard, Weak,
    atomic::{AtomicBool, Ordering},
};

/// A fresh named completion can issue exactly one writing-store initialization.
/// A returned receipt is neither this proof nor a way to reconstruct it.
pub(crate) struct FreshWritingSetup {
    receipt: EnrollmentReceipt,
    custody: WritingSetupCustody,
}

enum WritingSetupCustody {
    Live(LiveWritingSetup),
    #[cfg(test)]
    Fixture,
}

#[derive(Clone)]
struct LiveWritingSetup {
    owner: Weak<Mutex<CurrentReview>>,
    proposal: Arc<Proposal>,
    workspace: PathBuf,
}

impl LiveWritingSetup {
    fn current_for(&self, writing_only: bool) -> bool {
        let Some(owner) = self.owner.upgrade() else {
            return false;
        };
        // The account and writing custody may already be held. Do not wait on
        // another proposal or page transition while those guards are live.
        let Ok(current) = owner.try_lock() else {
            return false;
        };
        let exact = current
            .proposal
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &self.proposal))
            && current
                .attempt
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, &self.proposal));
        drop(current);
        exact
            && (!writing_only || self.proposal.writing_requested)
            && self.proposal.intent.permits_new_admission()
            && self.proposal.workspace.is_current(&self.workspace)
    }

    fn current(&self) -> bool {
        self.current_for(true)
    }
}

impl FreshWritingSetup {
    pub(crate) fn receipt(&self) -> &EnrollmentReceipt {
        &self.receipt
    }

    pub(crate) fn current(&self) -> bool {
        match &self.custody {
            WritingSetupCustody::Live(live) => live.current(),
            #[cfg(test)]
            WritingSetupCustody::Fixture => true,
        }
    }
    /// Only the live original setup can issue an unused employer owner.
    /// No later recovery or writing-preference change can grant first use.
    pub(crate) fn current_for_employer_decisions(&self) -> bool {
        match &self.custody {
            WritingSetupCustody::Live(live) => live.current_for(false),
            #[cfg(test)]
            WritingSetupCustody::Fixture => false,
        }
    }

    /// The report-specific first-use witness is independent of writing preferences.
    /// A recovered or test-derived writing setup is not a fresh report enrollment.
    pub(crate) fn current_for_reports(&self) -> bool {
        match &self.custody {
            WritingSetupCustody::Live(live) => live.current_for(false),
            #[cfg(test)]
            WritingSetupCustody::Fixture => false,
        }
    }

    pub(crate) fn current_for_private_experiences(&self) -> bool {
        match &self.custody {
            WritingSetupCustody::Live(live) => live.current_for(false),
            #[cfg(test)]
            WritingSetupCustody::Fixture => false,
        }
    }
}

struct Consent {
    named_confirmation_admitted: bool,
}
struct PublicationConsent<'a> {
    _held: MutexGuard<'a, Consent>,
}
impl ProvisionalEffectCustody for PublicationConsent<'_> {}

pub(super) struct SeparateApplicantIntent {
    owner: [u8; 16],
    recovery: [u8; 16],
    original: ReviewedPreparation,
    live: AtomicBool,
    withdrawal_requested: AtomicBool,
    consent: Mutex<Consent>,
    writing_root: Mutex<Option<OriginalWritingRoot>>,
    first_use_spent: AtomicBool,
    /// A confirmation of this review may have stored something.
    may_have_written: AtomicBool,
    /// It may have created the control directory, and stored something in it.
    may_have_created_control: AtomicBool,
    /// The admitted confirmation has returned and can no longer commit.
    returned: AtomicBool,
    /// Why that confirmation was refused, as far as it is known.
    refused_by: Mutex<Option<SetupRefusal>>,
    /// Nothing is stored, so the review can be confirmed or replaced again.
    stored_nothing: Mutex<Option<SetupRefusal>>,
}

struct OriginalWritingRoot {
    id: Uuid,
    directory: File,
    settled: Option<SettledNamedEnrollment>,
}

pub(super) fn frozen_intent(
    reviewed: &ReviewedPreparation,
    principal: u32,
    workspace: &ObjectWitness,
    presentation: Option<&ApplicantReviewPresentation>,
) -> Option<[u8; 32]> {
    let ApplicantContext::DistinctNew { proof_generation } = reviewed.expected else {
        return None;
    };
    let canonical = serde_json::to_vec(&(
        "review_separate_applicant_v1",
        Uuid::from_bytes(reviewed.operation),
        Uuid::from_bytes(reviewed.review),
        reviewed.applicant,
        proof_generation,
        principal,
        workspace,
    ))
    .ok()?;
    let digest = match presentation {
        Some(presentation) => {
            let named =
                serde_json::to_vec(&("review_named_new_applicant_v1", canonical, presentation))
                    .ok()?;
            Sha256::digest(named)
        }
        None => Sha256::digest(canonical),
    };
    Some(digest.into())
}

impl SeparateApplicantIntent {
    pub(super) fn withdraw(&self) {
        self.withdrawal_requested.store(true, Ordering::Release);
        if let Ok(_held) = self.consent.lock() {
            self.live.store(false, Ordering::Release);
        }
    }
    fn live(&self) -> bool {
        self.live.load(Ordering::Acquire)
    }
    fn permits_new_admission(&self) -> bool {
        self.live() && !self.withdrawal_requested.load(Ordering::Acquire)
    }

    pub(super) fn new(
        operation: Uuid,
        review: Uuid,
        workspace: &ReviewWorkspace,
        presentation: Option<&ApplicantReviewPresentation>,
    ) -> Option<Self> {
        let applicant = *Uuid::new_v4().as_bytes();
        let proof_generation = *Uuid::new_v4().as_bytes();
        let mut original = ReviewedPreparation {
            operation: *operation.as_bytes(),
            review: *review.as_bytes(),
            applicant,
            intent_digest: [0; 32],
            expected: ApplicantContext::DistinctNew { proof_generation },
        };
        original.intent_digest = frozen_intent(
            &original,
            workspace.principal(),
            workspace.original_identity(),
            presentation,
        )?;
        Some(Self {
            owner: *Uuid::new_v4().as_bytes(),
            recovery: *Uuid::new_v4().as_bytes(),
            original,
            live: AtomicBool::new(true),
            withdrawal_requested: AtomicBool::new(false),
            consent: Mutex::new(Consent {
                named_confirmation_admitted: false,
            }),
            writing_root: Mutex::new(None),
            first_use_spent: AtomicBool::new(false),
            may_have_written: AtomicBool::new(false),
            may_have_created_control: AtomicBool::new(false),
            returned: AtomicBool::new(false),
            refused_by: Mutex::new(None),
            stored_nothing: Mutex::new(None),
        })
    }
}

impl SeparateApplicantIntent {
    fn stored_nothing(&self) -> Option<SetupRefusal> {
        self.stored_nothing.lock().ok().and_then(|cause| *cause)
    }

    /// Whether a writer of this review certified what it had stored.
    fn settled(&self) -> bool {
        self.writing_root
            .lock()
            .is_ok_and(|root| root.as_ref().is_some_and(|root| root.settled.is_some()))
    }

    /// The returned confirmation has no completed writer.
    fn returned_unsettled(&self) -> bool {
        self.returned.load(Ordering::Acquire) && !self.settled()
    }

    /// Answer `not_set_up` for a returned confirmation without a completed
    /// writer when the control directory is positively absent.
    fn find_nothing_stored(&self, config: &Path) -> Option<SetupRefusal> {
        if !matches!(enrollment_directory_recorded(config), Ok(false)) {
            return None;
        }
        let cause = self
            .refused_by
            .lock()
            .ok()
            .and_then(|cause| *cause)
            .unwrap_or(SetupRefusal::Unverified);
        *self.stored_nothing.lock().ok()? = Some(cause);
        Some(cause)
    }

    /// Whether the returned confirmation wrote nothing into a control
    /// directory and yet one is there, which another owner must then have made.
    fn set_up_elsewhere(&self, config: &Path) -> bool {
        self.returned_unsettled()
            && !self.may_have_created_control.load(Ordering::Acquire)
            && matches!(enrollment_directory_recorded(config), Ok(true))
    }
}

/// Why the confirmation which just ran on this thread was refused, as far as
/// it is known.
fn refusal_now() -> SetupRefusal {
    if short_of_watches() {
        SetupRefusal::WatchLimit
    } else if take_lock_contention() {
        SetupRefusal::Busy
    } else {
        SetupRefusal::Unverified
    }
}

impl CurrentReview {
    /// An attempt which stored nothing no longer holds the page.
    pub(super) fn release_unwritten_attempt(&mut self) {
        if self
            .attempt
            .as_ref()
            .is_some_and(|attempt| attempt.intent.stored_nothing().is_some())
        {
            self.attempt = None;
        }
    }
}

impl Proposal {
    /// The same reviewed person with internal references which were never
    /// used, after a confirmation which stored nothing. Every check of the
    /// first review is made again, on the same folder.
    fn unused_again(&self, location: &Path, generation: Uuid) -> Option<Proposal> {
        let (config, _) = self.control.as_ref()?;
        let presentation = self.presentation.clone()?;
        let workspace = ReviewWorkspace::open(location).ok()?;
        if !workspace
            .original_identity()
            .is_same_object(self.workspace.original_identity())
        {
            return None;
        }
        let anchor = FirstUseAnchor::open(config, &workspace).ok()?;
        let operation = Uuid::new_v4();
        let intent =
            SeparateApplicantIntent::new(operation, generation, &workspace, Some(&presentation))?;
        workspace.original_route_is_current().then(|| Proposal {
            request: self.request,
            operation,
            presentation: Some(presentation),
            writing_requested: self.writing_requested,
            control: Some((config.clone(), anchor)),
            workspace,
            intent,
        })
    }
}

/// A separate deliberate admission for the exact named Review. The writer
/// must use the frozen presentation and original native workspace from here.
/// Holding it orders withdrawal with the operation. It grants no result or
/// cold person authority by itself.
pub(crate) struct HeldNamedApplicantConfirmation<'a> {
    proposal: &'a Proposal,
    presentation: &'a ApplicantReviewPresentation,
    #[cfg(test)]
    consent: Option<MutexGuard<'a, Consent>>,
}

impl<'review> HeldNamedApplicantConfirmation<'review> {
    #[cfg(test)]
    pub(crate) fn presentation(&self) -> &ApplicantReviewPresentation {
        self.presentation
    }

    pub(crate) fn reviewed(&self) -> &ReviewedPreparation {
        &self.proposal.intent.original
    }

    pub(crate) fn workspace(&self) -> &ReviewWorkspace {
        &self.proposal.workspace
    }

    pub(crate) fn is_current(&self) -> bool {
        self.proposal.intent.live() && self.workspace().original_route_is_current()
    }

    #[cfg(test)]
    pub(crate) fn prepare_original_registry(
        &self,
        app_config: &Path,
        app_workspace: &Path,
    ) -> Result<PreparationStatus, Unconfirmed> {
        self.prepare_original_registry_observed(app_config, app_workspace, |_| {})
    }

    #[cfg(test)]
    fn prepare_original_registry_observed(
        &self,
        app_config: &Path,
        app_workspace: &Path,
        observe: impl FnMut(Cut),
    ) -> Result<PreparationStatus, Unconfirmed> {
        let content = PreparedRegistryContent::new()?;
        let scope = self.first_use_scope(app_workspace, &content)?;
        prepare_named_registry(app_config, app_workspace, scope, observe)
    }

    #[cfg(test)]
    pub(crate) fn enroll_original_registry(
        &self,
        app_config: &Path,
        app_workspace: &Path,
    ) -> Result<crate::applicant_enrollment_commands::EnrollmentReceipt, Unconfirmed> {
        self.enroll_original_registry_observed(app_config, app_workspace, |_| {})
            .map(|settled| settled.receipt)
    }

    fn enroll_original_registry_observed(
        &self,
        app_config: &Path,
        app_workspace: &Path,
        observe: impl FnMut(Cut),
    ) -> Result<SettledNamedEnrollment, Unconfirmed> {
        let content = PreparedRegistryContent::new()?;
        let scope = self.first_use_scope(app_workspace, &content)?;
        enroll_named_registry(app_config, app_workspace, scope, observe, |id, root| {
            self.workspace().observe_original(&root, false)?;
            *self
                .proposal
                .intent
                .writing_root
                .lock()
                .map_err(|_| Unconfirmed)? = Some(OriginalWritingRoot {
                id,
                directory: root,
                settled: None,
            });
            Ok(())
        })
    }

    fn first_use_scope<'a>(
        &'a self,
        app_workspace: &Path,
        content: &'a PreparedRegistryContent,
    ) -> Result<NamedRegistryPreparation<'a, 'review>, Unconfirmed> {
        if !self.proposal.intent.live()
            || !self.workspace().is_current(app_workspace)
            || self
                .proposal
                .intent
                .first_use_spent
                .swap(true, Ordering::AcqRel)
        {
            return Err(Unconfirmed);
        }
        Ok(NamedRegistryPreparation {
            confirmation: self,
            initialization_available: Cell::new(true),
            content,
        })
    }
}

#[cfg(test)]
impl ApplicantSetupReviews {
    pub(crate) fn with_named_applicant_confirmation<T>(
        &self,
        location: &Path,
        review_id: Uuid,
        confirm: impl FnOnce(&HeldNamedApplicantConfirmation<'_>) -> T,
    ) -> Option<T> {
        if review_id.get_version_num() != 4 || review_id.get_variant() != uuid::Variant::RFC4122 {
            return None;
        }
        let proposal = {
            let current = self.0.lock().ok()?;
            let proposal = current.proposal.as_ref()?;
            if proposal.presentation.as_ref()?.review_id != review_id
                || current.generation.as_bytes() != &proposal.intent.original.review
            {
                return None;
            }
            Arc::clone(proposal)
        };
        let outcome = {
            let mut consent = proposal.intent.consent.lock().ok()?;
            if !proposal.intent.live()
                || consent.named_confirmation_admitted
                || !proposal.workspace.is_current(location)
            {
                return None;
            }
            consent.named_confirmation_admitted = true;
            let held = HeldNamedApplicantConfirmation {
                proposal: &proposal,
                presentation: proposal.presentation.as_ref()?,
                consent: Some(consent),
            };
            let outcome = confirm(&held);
            held.is_current().then_some(outcome)?
        };
        // Retirement orders the proposal mutex before consent. Only check
        // response ownership after the confirmation lease has been released.
        let current = self.0.lock().ok()?;
        (current
            .proposal
            .as_ref()
            .is_some_and(|active| Arc::ptr_eq(active, &proposal))
            && current.generation.as_bytes() == &proposal.intent.original.review
            && proposal.workspace.is_current(location))
        .then_some(outcome)
    }
}

struct HeldPersonChoice {
    proposal: Arc<Proposal>,
    action: Action,
    warm_original: bool,
}
struct AdmittedPersonEffect<'a> {
    _original: &'a Proposal,
}
impl ProvisionalEffectCustody for AdmittedPersonEffect<'_> {}

fn owns_published_effect(
    proposal: &Proposal,
    original: &PublishedControl,
    bound_child: Option<&ObjectWitness>,
    effect: ProvisionalEffect,
) -> bool {
    original.reviewed == proposal.intent.original
        && original.origin.owner == proposal.intent.owner
        && original.origin.principal == proposal.workspace.principal()
        && original
            .origin
            .workspace
            .is_same_object(proposal.workspace.original_identity())
        && original.recovery_context == proposal.intent.recovery
        && original.child_reservation.is_some()
        && (effect == ProvisionalEffect::CreateRegistryWorkspace) != bound_child.is_some()
}

/// File admissions borrow the already-held confirmation. None of these
/// callbacks reenters the proposal owner or takes the consent mutex again.
pub(crate) struct NamedRegistryPreparation<'a, 'review> {
    confirmation: &'a HeldNamedApplicantConfirmation<'review>,
    initialization_available: Cell<bool>,
    content: &'a PreparedRegistryContent,
}

impl<'a, 'review> NamedRegistryPreparation<'a, 'review> {
    pub(crate) fn original_enrollment_inputs(
        &self,
    ) -> (
        &'a PreparedRegistryContent,
        &'review ApplicantReviewPresentation,
    ) {
        (self.content, self.confirmation.presentation)
    }
}

impl HeldApplicantReview for NamedRegistryPreparation<'_, '_> {
    fn owner(&self) -> [u8; 16] {
        self.confirmation.proposal.intent.owner
    }
    fn reviewed(&self) -> &ReviewedPreparation {
        self.confirmation.reviewed()
    }
    fn current(&self) -> &ApplicantContext {
        &self.reviewed().expected
    }
    fn recovery_context(&self) -> [u8; 16] {
        self.confirmation.proposal.intent.recovery
    }
    fn workspace(&self) -> &File {
        self.confirmation.workspace().original_directory()
    }
    fn workspace_witness(&self) -> &ObjectWitness {
        self.confirmation.workspace().original_identity()
    }
    fn original_bindings_current(&self) -> bool {
        self.confirmation.is_current() && self.content.current()
    }
    fn current_for_release(&self) -> bool {
        self.original_bindings_current()
    }
    fn take_initialization_grant(&self) -> bool {
        self.initialization_available.replace(false)
    }
    fn requires_new_registry_workspace(&self) -> bool {
        true
    }
    fn observe_original(&self, original: &File, immutable: bool) -> Result<(), Unconfirmed> {
        self.confirmation
            .workspace()
            .observe_original(original, immutable)
    }
    fn watch_registry_changes(&self, file: &File) -> Result<(), Unconfirmed> {
        self.confirmation
            .workspace()
            .observe_original(file, false)?;
        self.content.watch(file)
    }
    fn watch_original_journal(&self, file: &File) -> Result<(), Unconfirmed> {
        // Closing the newly created writable descriptor is expected. Watching
        // content changes still detects a modified and restored empty peer.
        self.watch_registry_changes(file)
    }
    fn hold_named_storage_effect(&self) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        #[cfg(test)]
        if self.confirmation.consent.is_some() {
            return self.original_bindings_current().then(|| {
                Box::new(AdmittedPersonEffect {
                    _original: self.confirmation.proposal,
                }) as _
            });
        }
        let held = self.confirmation.proposal.intent.consent.lock().ok()?;
        (self.confirmation.proposal.intent.permits_new_admission()
            && self.original_bindings_current())
        .then(|| Box::new(PublicationConsent { _held: held }) as _)
    }
    fn hold_control_publication(&self) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        self.hold_named_storage_effect()
    }
    fn note_first_write(&self) {
        self.confirmation
            .proposal
            .intent
            .may_have_written
            .store(true, Ordering::Release);
    }
    fn note_control_directory_creation(&self) {
        self.confirmation
            .proposal
            .intent
            .may_have_created_control
            .store(true, Ordering::Release);
    }
    fn hold_published_effect(
        &self,
        original: &PublishedControl,
        bound_child: Option<&ObjectWitness>,
        effect: ProvisionalEffect,
        rejoin: &mut dyn FnMut() -> bool,
    ) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        let admitted = self.hold_named_storage_effect()?;
        if !owns_published_effect(self.confirmation.proposal, original, bound_child, effect)
            || !rejoin()
            || !self.original_bindings_current()
        {
            return None;
        }
        Some(admitted)
    }
}

struct RegistryReviewLease<'a> {
    original: &'a Proposal,
    warm_original: bool,
    _consent: Option<MutexGuard<'a, Consent>>,
}

impl PassiveRegistryConsent for RegistryReviewLease<'_> {
    fn original_review_current(&self) -> bool {
        (self.warm_original || self.original.intent.live())
            && self.original.workspace.original_route_is_current()
    }
}

impl HeldApplicantReview for HeldPersonChoice {
    fn current_for_release(&self) -> bool {
        (self.warm_original || self.proposal.intent.live())
            && self.proposal.workspace.original_route_is_current()
    }
    fn hold_passive_registry(&self) -> Option<Box<dyn PassiveRegistryConsent + '_>> {
        if self.action != Action::Check {
            return None;
        }
        let lease = RegistryReviewLease {
            original: &self.proposal,
            warm_original: self.warm_original,
            _consent: if self.warm_original {
                None
            } else {
                Some(self.proposal.intent.consent.lock().ok()?)
            },
        };
        if !lease.original_review_current() {
            return None;
        }
        Some(Box::new(lease))
    }
    fn observe_original(
        &self,
        original: &File,
        immutable: bool,
    ) -> Result<(), crate::applicant_enrollment_bootstrap::linux::Unconfirmed> {
        self.proposal
            .workspace
            .observe_original(original, immutable)
    }
    fn watch_registry_changes(
        &self,
        file: &File,
    ) -> Result<(), crate::applicant_enrollment_bootstrap::linux::Unconfirmed> {
        self.proposal.workspace.watch_registry_changes(file)
    }
    fn hold_published_effect(
        &self,
        original: &PublishedControl,
        bound_child: Option<&ObjectWitness>,
        effect: ProvisionalEffect,
        rejoin: &mut dyn FnMut() -> bool,
    ) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        let proposal = &self.proposal;
        let consent = proposal.intent.consent.lock().ok()?;
        if !proposal.intent.live()
            || !owns_published_effect(proposal, original, bound_child, effect)
            || !rejoin()
            || !proposal.workspace.original_route_is_current()
        {
            return None;
        }
        drop(consent);
        Some(Box::new(AdmittedPersonEffect {
            _original: proposal,
        }))
    }
    fn hold_control_publication(&self) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        if self.warm_original {
            return Some(Box::new(()));
        }
        let held = self.proposal.intent.consent.lock().ok()?;
        if !self.proposal.intent.permits_new_admission() {
            return None;
        }
        Some(Box::new(PublicationConsent { _held: held }))
    }
    fn original_bindings_current(&self) -> bool {
        self.proposal.workspace.original_route_is_current()
    }
    fn owner(&self) -> [u8; 16] {
        self.proposal.intent.owner
    }
    fn reviewed(&self) -> &ReviewedPreparation {
        &self.proposal.intent.original
    }
    fn current(&self) -> &ApplicantContext {
        &self.proposal.intent.original.expected
    }
    fn recovery_context(&self) -> [u8; 16] {
        self.proposal.intent.recovery
    }
    fn workspace(&self) -> &File {
        self.proposal.workspace.original_directory()
    }
    fn workspace_witness(&self) -> &ObjectWitness {
        self.proposal.workspace.original_identity()
    }
    fn take_initialization_grant(&self) -> bool {
        // The entire first control publication holds this proposal's live
        // consent guard. Consume its grant once within that interval.
        self.action == Action::Confirm
            && !self
                .proposal
                .intent
                .first_use_spent
                .swap(true, Ordering::AcqRel)
    }
    fn requires_new_registry_workspace(&self) -> bool {
        true
    }
}

impl ApplicantReviewAuthority for ApplicantSetupReviews {
    fn hold<'a>(
        &'a self,
        location: &Path,
        operation: [u8; 16],
        context: [u8; 16],
        action: Action,
    ) -> Option<Box<dyn HeldApplicantReview + 'a>> {
        let mut current = self.0.lock().ok()?;
        let proposal = current.proposal.as_ref()?;
        // A named Review is only a presentation. It needs its own deliberate
        // admission even if a caller holds the internal preparation references.
        if proposal.presentation.is_some() {
            return None;
        }
        let expected = if action == Action::Confirm {
            proposal.intent.original.review
        } else {
            proposal.intent.recovery
        };
        if proposal.intent.original.operation != operation
            || context != expected
            || *current.generation.as_bytes() != proposal.intent.original.review
        {
            return None;
        }
        if !proposal.workspace.is_current(location) {
            current.retire();
            return None;
        }
        Some(Box::new(HeldPersonChoice {
            proposal: Arc::clone(proposal),
            action,
            warm_original: false,
        }))
    }
}

impl ApplicantSetupReviews {
    pub(crate) fn first_use_status(&self, config: &Path, location: &Path) -> NamedEnrollmentResult {
        let Ok(mut current) = self.0.lock() else {
            return NamedEnrollmentResult::Held;
        };
        current.release_unwritten_attempt();
        if let Some(attempt) = &current.attempt {
            return match &attempt.presentation {
                Some(presentation)
                    // Check can still look at what an unsettled one stored.
                    if (attempt.workspace.is_current(location)
                        || attempt.intent.returned_unsettled())
                        && !attempt.intent.set_up_elsewhere(config)
                        && attempt
                            .control
                            .as_ref()
                            .is_some_and(|(reviewed, _)| reviewed == config) =>
                {
                    NamedEnrollmentResult::Original {
                        review_id: presentation.review_id,
                    }
                }
                _ => NamedEnrollmentResult::Held,
            };
        }
        drop(current);
        if ReviewWorkspace::open(location)
            .and_then(|workspace| FirstUseAnchor::open(config, &workspace))
            .is_ok()
        {
            NamedEnrollmentResult::Ready
        } else {
            NamedEnrollmentResult::Held
        }
    }

    pub(crate) fn confirm_named(
        &self,
        config: &Path,
        location: &Path,
        review_id: Uuid,
    ) -> NamedEnrollmentResult {
        self.confirm_named_observed(config, location, review_id, |_| {})
    }

    /// Only an explicit fresh confirmation can authorize the separate empty
    /// writing store. Enrollment is already settled before provisioning begins.
    pub(crate) fn confirm_named_with_writing(
        &self,
        config: &Path,
        location: &Path,
        review_id: Uuid,
    ) -> (NamedEnrollmentResult, Option<bool>) {
        self.confirm_named_with_writing_observed(config, location, review_id, || {})
    }

    fn confirm_named_with_writing_observed(
        &self,
        config: &Path,
        location: &Path,
        review_id: Uuid,
        before_initialization: impl FnOnce(),
    ) -> (NamedEnrollmentResult, Option<bool>) {
        let (result, setup) =
            self.confirm_named_with_fresh_proof(config, location, review_id, true, |_| {});
        let Some(setup) = setup else {
            return (result, None);
        };
        before_initialization();
        let _ = report_store::issue_unused(config, location, &setup);
        let _ = exclusion_store::issue_unused(config, location, &setup);
        let _ = experience_store::issue_unused(config, location, &setup);
        let prepared = Self::prepare_empty_writing_store(config, location, setup).is_ok();
        (result, Some(prepared))
    }

    fn prepare_empty_writing_store(
        config: &Path,
        location: &Path,
        setup: FreshWritingSetup,
    ) -> Result<(), Unconfirmed> {
        let live = match &setup.custody {
            WritingSetupCustody::Live(live) => live.clone(),
            #[cfg(test)]
            WritingSetupCustody::Fixture => return Err(Unconfirmed),
        };
        let mut permit = Some(writing_store::issue_confirmed_initialization(
            config, location, setup,
        )?);
        let pending = with_protected_writing(config, location, WritingAccess::Write, |held| {
            writing_store::prepare(held, WritingStoreRequest::Initialize(&mut permit), |_| {
                Ok(())
            })
        })?;
        if permit.is_some() || !live.current() {
            return Err(Unconfirmed);
        }
        let settled = with_protected_writing(config, location, WritingAccess::Read, |held| {
            if !live.current() {
                return Err(Unconfirmed);
            }
            pending.release(held)
        })?
        .outcome()?;
        if !matches!(settled.outcome, WritingStoreState::Open)
            || settled.snapshot.current.is_some()
            || !settled.snapshot.previous.is_empty()
            || settled.snapshot.pending.is_some()
            || settled.snapshot.recent_change.is_some()
            || !live.current()
        {
            return Err(Unconfirmed);
        }
        Ok(())
    }

    /// The isolated fixture tests consume the same one fresh completion proof,
    /// while keeping later storage cuts separately controllable.
    #[cfg(test)]
    fn confirm_named_for_writing_store(
        &self,
        config: &Path,
        location: &Path,
        review_id: Uuid,
    ) -> Result<(EnrollmentReceipt, WritingStoreInitialization), Unconfirmed> {
        let (_, setup) =
            self.confirm_named_with_fresh_proof(config, location, review_id, true, |_| {});
        let setup = setup
            .filter(FreshWritingSetup::current)
            .ok_or(Unconfirmed)?;
        let receipt = setup.receipt;
        let permit = writing_store::issue_fixture_initialization(
            config,
            location,
            FreshWritingSetup {
                receipt: receipt.clone(),
                custody: WritingSetupCustody::Fixture,
            },
        )?;
        Ok((receipt, permit))
    }

    fn confirm_named_observed(
        &self,
        config: &Path,
        location: &Path,
        review_id: Uuid,
        observe: impl FnMut(Cut),
    ) -> NamedEnrollmentResult {
        let (result, setup) =
            self.confirm_named_with_fresh_proof(config, location, review_id, false, observe);
        if let Some(setup) = setup {
            // Issue independent unused witnesses. Neither creates a database
            // until the person confirms the first action in that domain.
            let _ = report_store::issue_unused(config, location, &setup);
            let _ = exclusion_store::issue_unused(config, location, &setup);
            let _ = experience_store::issue_unused(config, location, &setup);
        }
        result
    }

    fn confirm_named_with_fresh_proof(
        &self,
        config: &Path,
        location: &Path,
        review_id: Uuid,
        writing_requested: bool,
        mut observe: impl FnMut(Cut),
    ) -> (NamedEnrollmentResult, Option<FreshWritingSetup>) {
        let proposal = {
            let Ok(mut current) = self.0.lock() else {
                return (NamedEnrollmentResult::Held, None);
            };
            // A deliberate confirmation of a review which stored nothing.
            if let Some(spent) = current.proposal.as_ref().cloned()
                && spent.intent.stored_nothing().is_some()
                && spent.writing_requested == writing_requested
                && spent
                    .presentation
                    .as_ref()
                    .is_some_and(|p| p.review_id == review_id)
                && spent
                    .control
                    .as_ref()
                    .is_some_and(|(reviewed, _)| reviewed == config)
            {
                forget_watch_shortage();
                let _ = take_lock_contention();
                let Some(unused) = spent.unused_again(location, current.generation) else {
                    // A check no longer passes, perhaps because a setup is
                    // stored by now. Only its absence allows `not_set_up`.
                    let cause = refusal_now();
                    if let Ok(mut refused_by) = spent.intent.refused_by.lock() {
                        *refused_by = Some(cause);
                    }
                    let result = spent
                        .intent
                        .find_nothing_stored(config)
                        .map_or(NamedEnrollmentResult::Held, |cause| {
                            NamedEnrollmentResult::NotSetUp { review_id, cause }
                        });
                    return (result, None);
                };
                current.attempt = None;
                current.proposal = Some(Arc::new(unused));
            }
            if let Some(attempt) = &current.attempt {
                if attempt.writing_requested != writing_requested {
                    return (NamedEnrollmentResult::Held, None);
                }
                drop(current);
                return (self.check_named(config, location, review_id), None);
            }
            let Some(proposal) = current.proposal.as_ref().cloned() else {
                return (NamedEnrollmentResult::Held, None);
            };
            // A different confirmation purpose cannot consume the existing
            // reviewed intention or be interpreted as approval to prepare storage.
            if proposal.writing_requested != writing_requested {
                return (NamedEnrollmentResult::Held, None);
            }
            let Some((reviewed_config, anchor)) = &proposal.control else {
                return (NamedEnrollmentResult::Held, None);
            };
            let Ok(mut consent) = proposal.intent.consent.lock() else {
                return (NamedEnrollmentResult::Held, None);
            };
            if proposal
                .presentation
                .as_ref()
                .is_none_or(|p| p.review_id != review_id)
                || !proposal.intent.permits_new_admission()
                || consent.named_confirmation_admitted
                || !proposal.workspace.is_current(location)
                || reviewed_config != config
                || !anchor.available()
            {
                return (NamedEnrollmentResult::Held, None);
            }
            consent.named_confirmation_admitted = true;
            current.attempt = Some(Arc::clone(&proposal));
            drop(consent);
            proposal
        };
        let Some(presentation) = proposal.presentation.as_ref() else {
            return (NamedEnrollmentResult::Held, None);
        };
        let confirmation = HeldNamedApplicantConfirmation {
            proposal: &proposal,
            presentation,
            #[cfg(test)]
            consent: None,
        };
        // Only a writer that proved original finalization through close can
        // certify durability. Visible rows alone cannot settle uncertainty.
        let mut completed_fresh = false;
        let mut fresh_receipt = None;
        forget_watch_shortage();
        let _ = take_lock_contention();
        if let Ok(settled) =
            confirmation.enroll_original_registry_observed(config, location, |cut| {
                if cut == Cut::SettlementComplete {
                    completed_fresh = true;
                }
                observe(cut);
            })
            && let Ok(mut root) = proposal.intent.writing_root.lock()
            && let Some(root) = root.as_mut()
        {
            if completed_fresh {
                fresh_receipt = Some(settled.receipt.clone());
            }
            root.settled = Some(settled);
        }
        let intent = &proposal.intent;
        if !intent.settled() {
            let cause = refusal_now();
            if let Ok(mut refused_by) = intent.refused_by.lock() {
                *refused_by = Some(cause);
            }
        }
        intent.returned.store(true, Ordering::Release);
        let result = if intent.settled() {
            self.check_named(config, location, review_id)
        } else {
            // Before the first write the refusal is certain to have stored
            // nothing. After it, only Check says what is there.
            let unwritten = !intent.may_have_written.load(Ordering::Acquire);
            match unwritten
                .then(|| intent.find_nothing_stored(config))
                .flatten()
            {
                Some(cause) => NamedEnrollmentResult::NotSetUp { review_id, cause },
                None if intent.set_up_elsewhere(config) => NamedEnrollmentResult::Held,
                None => NamedEnrollmentResult::Pending { review_id },
            }
        };
        let still_present = self.0.lock().is_ok_and(|current| {
            current
                .proposal
                .as_ref()
                .is_some_and(|active| Arc::ptr_eq(active, &proposal))
        });
        if still_present {
            let setup = match (&result, fresh_receipt) {
                (
                    NamedEnrollmentResult::Confirmed {
                        receipt,
                        restart_verified: true,
                        ..
                    },
                    Some(fresh),
                ) if *receipt == fresh && receipt.operation_id == proposal.operation => {
                    let setup = FreshWritingSetup {
                        receipt: fresh,
                        custody: WritingSetupCustody::Live(LiveWritingSetup {
                            owner: Arc::downgrade(&self.0),
                            proposal: Arc::clone(&proposal),
                            workspace: location.to_owned(),
                        }),
                    };
                    setup.current_for_reports().then_some(setup)
                }
                _ => None,
            };
            (result, setup)
        } else {
            (NamedEnrollmentResult::Held, None)
        }
    }

    pub(crate) fn check_named(
        &self,
        config: &Path,
        location: &Path,
        review_id: Uuid,
    ) -> NamedEnrollmentResult {
        self.check_named_observed(config, location, review_id, || {})
    }

    fn check_named_observed(
        &self,
        config: &Path,
        location: &Path,
        review_id: Uuid,
        before_reply: impl FnOnce(),
    ) -> NamedEnrollmentResult {
        let original = self
            .0
            .lock()
            .ok()
            .and_then(|current| current.attempt.clone());
        let Some(original) = original.filter(|proposal| {
            proposal
                .presentation
                .as_ref()
                .is_some_and(|p| p.review_id == review_id)
                && proposal
                    .control
                    .as_ref()
                    .is_some_and(|(reviewed, _)| reviewed == config)
        }) else {
            return NamedEnrollmentResult::Held;
        };
        // Another owner can have stored a setup since the last look.
        if original.intent.stored_nothing().is_some() || original.intent.returned_unsettled() {
            // No writer certified anything, so only what is stored can tell.
            if let Some(cause) = original.intent.find_nothing_stored(config) {
                return NamedEnrollmentResult::NotSetUp { review_id, cause };
            }
            return match enrollment_directory_recorded(config) {
                Ok(true)
                    if original
                        .intent
                        .may_have_created_control
                        .load(Ordering::Acquire) =>
                {
                    NamedEnrollmentResult::Unfinished { review_id }
                }
                Ok(true) => NamedEnrollmentResult::Held,
                _ => NamedEnrollmentResult::Pending { review_id },
            };
        }
        if !original.workspace.is_current(location) {
            return NamedEnrollmentResult::Held;
        }
        let Some(presentation) = original.presentation.as_ref() else {
            return NamedEnrollmentResult::Held;
        };
        let result = original.intent.writing_root.lock().ok().and_then(|root| {
            let root = root.as_ref()?;
            let settled = root.settled.as_ref()?;
            read_named_receipt(
                config,
                location,
                HeldPersonChoice {
                    proposal: Arc::clone(&original),
                    action: Action::Check,
                    warm_original: true,
                },
                root.id,
                &root.directory,
                presentation,
                settled,
            )
            .ok()
        });
        before_reply();
        if !self.0.lock().is_ok_and(|current| {
            current
                .attempt
                .as_ref()
                .is_some_and(|attempt| Arc::ptr_eq(attempt, &original))
        }) || !original.workspace.is_current(location)
        {
            return NamedEnrollmentResult::Held;
        }
        match result.and_then(|pending| pending.release()) {
            Some((receipt, restart_verified)) => NamedEnrollmentResult::Confirmed {
                review_id,
                receipt,
                presentation: presentation.clone(),
                restart_verified,
            },
            None => NamedEnrollmentResult::Pending { review_id },
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::local_letter_test_owner;
