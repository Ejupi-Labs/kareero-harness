//! The actual app's proposal owns the consent generation and proposed person.
//! Consent and the final physical readback order each individual admission.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::{
    Action, ApplicantContext, ObjectWitness, ReviewedPreparation,
    anchor::{ApplicantReviewAuthority, HeldApplicantReview},
};
#[cfg(test)]
use crate::applicant_enrollment_bootstrap::linux::{
    Cut, PreparationStatus, Unconfirmed,
    anchor::{
        PassiveRegistryConsent, PreparedRegistryContent, enroll_named_registry,
        prepare_named_registry,
    },
};
use crate::applicant_enrollment_bootstrap::linux::{
    ProvisionalEffect, ProvisionalEffectCustody, anchor::PublishedControl,
};
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::cell::Cell;
use std::fs::File;

use std::sync::{
    MutexGuard,
    atomic::{AtomicBool, Ordering},
};
struct Consent {
    live: bool,
    #[cfg(test)]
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
    consent: Mutex<Consent>,
    first_use_spent: AtomicBool,
}

impl SeparateApplicantIntent {
    pub(super) fn withdraw(&self) {
        if let Ok(mut state) = self.consent.lock() {
            state.live = false;
        }
    }
    fn live(&self) -> bool {
        self.consent.lock().is_ok_and(|state| state.live)
    }
    pub(super) fn new(
        operation: Uuid,
        review: Uuid,
        workspace: &ReviewWorkspace,
        presentation: Option<&ApplicantReviewPresentation>,
    ) -> Option<Self> {
        let applicant = *Uuid::new_v4().as_bytes();
        let proof_generation = *Uuid::new_v4().as_bytes();
        let principal = workspace.principal();
        let canonical = serde_json::to_vec(&(
            "review_separate_applicant_v1",
            operation,
            review,
            applicant,
            proof_generation,
            principal,
            workspace.original_identity(),
        ))
        .ok()?;
        let intent_digest = match presentation {
            Some(presentation) => {
                let named =
                    serde_json::to_vec(&("review_named_new_applicant_v1", canonical, presentation))
                        .ok()?;
                Sha256::digest(named)
            }
            None => Sha256::digest(canonical),
        }
        .into();
        Some(Self {
            owner: *Uuid::new_v4().as_bytes(),
            recovery: *Uuid::new_v4().as_bytes(),
            original: ReviewedPreparation {
                operation: *operation.as_bytes(),
                review: *review.as_bytes(),
                applicant,
                intent_digest,
                expected: ApplicantContext::DistinctNew { proof_generation },
            },
            consent: Mutex::new(Consent {
                live: true,
                #[cfg(test)]
                named_confirmation_admitted: false,
            }),
            first_use_spent: AtomicBool::new(false),
        })
    }
}

/// A separate deliberate admission for the exact named Review. The writer
/// must use the frozen presentation and original native workspace from here.
/// Holding it orders withdrawal with the operation. It grants no result or
/// cold person authority by itself.
#[cfg(test)]
pub(crate) struct HeldNamedApplicantConfirmation<'a> {
    proposal: &'a Proposal,
    presentation: &'a ApplicantReviewPresentation,
    consent: MutexGuard<'a, Consent>,
}

#[cfg(test)]
impl<'review> HeldNamedApplicantConfirmation<'review> {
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
        self.consent.live && self.workspace().original_route_is_current()
    }

    pub(crate) fn prepare_original_registry(
        &self,
        app_config: &Path,
        app_workspace: &Path,
    ) -> Result<PreparationStatus, Unconfirmed> {
        self.prepare_original_registry_observed(app_config, app_workspace, |_| {})
    }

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

    pub(crate) fn enroll_original_registry(
        &self,
        app_config: &Path,
        app_workspace: &Path,
    ) -> Result<crate::applicant_enrollment_commands::EnrollmentReceipt, Unconfirmed> {
        self.enroll_original_registry_observed(app_config, app_workspace, |_| {})
    }

    fn enroll_original_registry_observed(
        &self,
        app_config: &Path,
        app_workspace: &Path,
        observe: impl FnMut(Cut),
    ) -> Result<crate::applicant_enrollment_commands::EnrollmentReceipt, Unconfirmed> {
        let content = PreparedRegistryContent::new()?;
        let scope = self.first_use_scope(app_workspace, &content)?;
        enroll_named_registry(app_config, app_workspace, scope, observe)
    }

    fn first_use_scope<'a>(
        &'a self,
        app_workspace: &Path,
        content: &'a PreparedRegistryContent,
    ) -> Result<NamedRegistryPreparation<'a, 'review>, Unconfirmed> {
        if !self.consent.live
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
            if !consent.live
                || consent.named_confirmation_admitted
                || !proposal.workspace.is_current(location)
            {
                return None;
            }
            consent.named_confirmation_admitted = true;
            let held = HeldNamedApplicantConfirmation {
                proposal: &proposal,
                presentation: proposal.presentation.as_ref()?,
                consent,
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
        && &original.origin.workspace == proposal.workspace.original_identity()
        && original.recovery_context == proposal.intent.recovery
        && original.child_reservation.is_some()
        && (effect == ProvisionalEffect::CreateRegistryWorkspace) != bound_child.is_some()
}

/// File admissions borrow the already-held confirmation. None of these
/// callbacks reenters the proposal owner or takes the consent mutex again.
#[cfg(test)]
pub(crate) struct NamedRegistryPreparation<'a, 'review> {
    confirmation: &'a HeldNamedApplicantConfirmation<'review>,
    initialization_available: Cell<bool>,
    content: &'a PreparedRegistryContent,
}

#[cfg(test)]
impl<'a, 'review> NamedRegistryPreparation<'a, 'review> {
    pub(crate) fn original_enrollment_inputs(
        &self,
    ) -> (&'a PreparedRegistryContent, &'review str, &'review str) {
        let presentation = self.confirmation.presentation;
        (
            self.content,
            &presentation.display_name,
            &presentation.workspace_code,
        )
    }
}

#[cfg(test)]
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
    fn hold_control_publication(&self) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        if !self.original_bindings_current() {
            return None;
        }
        Some(Box::new(AdmittedPersonEffect {
            _original: self.confirmation.proposal,
        }))
    }
    fn hold_published_effect(
        &self,
        original: &PublishedControl,
        bound_child: Option<&ObjectWitness>,
        effect: ProvisionalEffect,
        rejoin: &mut dyn FnMut() -> bool,
    ) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        let proposal = self.confirmation.proposal;
        if !owns_published_effect(proposal, original, bound_child, effect)
            || !self.original_bindings_current()
            || !rejoin()
            || !self.original_bindings_current()
        {
            return None;
        }
        Some(Box::new(AdmittedPersonEffect {
            _original: proposal,
        }))
    }
}

#[cfg(test)]
struct RegistryReviewLease<'a> {
    original: &'a Proposal,
    consent: MutexGuard<'a, Consent>,
}

#[cfg(test)]
impl PassiveRegistryConsent for RegistryReviewLease<'_> {
    fn original_review_current(&self) -> bool {
        self.consent.live && self.original.workspace.original_route_is_current()
    }
}

impl HeldApplicantReview for HeldPersonChoice {
    fn current_for_release(&self) -> bool {
        self.proposal.intent.live() && self.proposal.workspace.original_route_is_current()
    }
    #[cfg(test)]
    fn hold_passive_registry(&self) -> Option<Box<dyn PassiveRegistryConsent + '_>> {
        if self.action != Action::Check {
            return None;
        }
        let lease = RegistryReviewLease {
            original: &self.proposal,
            consent: self.proposal.intent.consent.lock().ok()?,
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
        if !consent.live
            || !owns_published_effect(proposal, original, bound_child, effect)
            || !rejoin()
            || !proposal.workspace.original_route_is_current()
        {
            return None;
        }
        Some(Box::new(AdmittedPersonEffect {
            _original: proposal,
        }))
    }
    fn hold_control_publication(&self) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        let held = self.proposal.intent.consent.lock().ok()?;
        if !held.live {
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
        }))
    }
}

#[cfg(test)]
mod tests;
