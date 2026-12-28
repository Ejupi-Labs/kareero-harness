//! Confirm role positions only while the original saved version and private
//! inspection workspace are held together. A record never starts an inspection.
use super::*;
use crate::{
    campaign_materials::draft_order::{
        original_export::reservation_guard::OriginalHoldError,
        saved_binding::required_passages::{InspectionPassageEvidence, MatchedPassages},
    },
    saved_cv_inspection::{
        contract::{AdmissionRequest, Hash, Id, ReservationResult},
        native_custody::{
            LaunchConfiguration, PassageAppend, PassageClaim, PassageConfirmation,
            PassagePositions, append_required_passages, claim_recorded_child,
            publish_bound_first_child, read_required_passages, reserve_bound_first_child,
        },
    },
};

#[cfg(all(
    target_arch = "aarch64",
    any(test, feature = "cv-inspection-workspace")
))]
#[path = "ordinary_saved_pages.rs"]
mod saved_pages;
#[cfg(all(test, target_arch = "aarch64"))]
pub(crate) use saved_pages::{SavedPages, read_selected_page};
#[cfg(all(
    target_arch = "aarch64",
    any(test, feature = "cv-inspection-workspace")
))]
pub(crate) use saved_pages::{has_saved_pages, read_installed_page};

pub(crate) struct Reading {
    pub record: Record,
    pub matched: MatchedPassages,
    pub confirmation: Option<PassageConfirmation>,
    pub inspection: Option<InspectionPassageEvidence>,
}

/// The view receives neither the account commitment nor the physical witnesses.
pub(crate) struct Offer {
    seal: ParentSeal,
    claim: PassageClaim,
    predecessor: Option<Uuid>,
}

impl Reading {
    pub(crate) fn offer(&self) -> Offer {
        Offer {
            seal: self.record.seal.clone(),
            claim: self.matched.claim.clone(),
            predecessor: self.confirmation.as_ref().map(|value| value.operation),
        }
    }
}

pub(super) fn compare(
    owner: &MaterialsWorkspace,
    source: &OriginalObservation,
    generation: Uuid,
) -> Result<MatchedPassages, Failure> {
    // Use the immutable birth of the account's workspace. The publication
    // endpoint can grow later and is checked separately on every read.
    let identity = serde_json::to_vec(&(
        "required-passages-workspace-owner-v1",
        owner.account_uid,
        owner.operation_id,
        owner.scope,
        &owner.birth_digest,
        generation,
    ))
    .map_err(|_| Failure::Workspace)?;
    source
        .required_passages(sha256(&identity))
        .map_err(|_| Failure::OriginalSave)
}

pub(crate) fn read(
    root: &Path,
    lookup: &Lookup,
    operation: Option<Uuid>,
    live: &dyn Fn() -> bool,
) -> Result<Reading, Failure> {
    if !live() {
        return Err(Failure::Workspace);
    }
    let held = Held::open(root, false).map_err(|_| Failure::Workspace)?;
    let Lifecycle::SetupSettled(setup, inspection) = &held.verified.lifecycle else {
        return Err(Failure::Inspection);
    };
    let source = held.read_source(lookup)?;
    observe_child(&held).map_err(|_| Failure::Inspection)?;
    let intact = || live() && held.source_physical(&source).is_ok();
    let evidence = verify_child(
        &held.records.workspace,
        &held.verified.lifecycle,
        (&source, &held.verified.binding),
        root,
        &intact,
        &|lock| held.account.parents.continuity.observe(lock, true).is_ok(),
    )
    .map_err(|_| Failure::Inspection)?;
    if evidence.status() != Status::Uninspected {
        return Err(Failure::Inspection);
    }
    let parent = || held.current();
    let owner = held.owner(&parent);
    // Opening the retained export here proves that a modern, original claim
    // exists. No writer transaction is requested by a read or a preparation.
    source
        .prepare_first_reservation(&owner)
        .map_err(|_| Failure::OriginalSave)?;
    let matched = compare(&held.verified.binding, &source, setup.generation)?;
    let confirmation = read_required_passages(
        &owner,
        (&child_witnesses(inspection), setup.generation),
        &matched.claim,
        operation,
        &intact,
    )
    .map_err(|_| Failure::Inspection)?;
    if confirmation
        .as_ref()
        .is_some_and(|entry| !matched.accepts(&entry.positions))
        || operation.is_some_and(|id| {
            confirmation
                .as_ref()
                .is_none_or(|entry| entry.operation != id)
        })
    {
        return Err(Failure::Inspection);
    }
    let inspection = matched
        .current_inspection_evidence(setup.generation, operation, confirmation.as_ref())
        .map_err(|_| Failure::Inspection)?;
    let record = held.release(source, evidence)?;
    if !live() {
        return Err(Failure::Workspace);
    }
    Ok(Reading {
        record,
        matched,
        confirmation,
        inspection,
    })
}

fn append(
    held: &Held,
    source: &OriginalObservation,
    expected: &Offer,
    operation: Uuid,
    positions: PassagePositions,
    consent: &dyn Consent,
) -> Result<PassageConfirmation, Failure> {
    let Lifecycle::SetupSettled(setup, inspection) = &held.verified.lifecycle else {
        return Err(Failure::Inspection);
    };
    observe_custody_child(held, inspection, false).map_err(|_| Failure::Inspection)?;
    let parent = || held.current();
    let owner = held.owner(&parent);
    let proof = source
        .prepare_first_reservation(&owner)
        .map_err(|_| Failure::OriginalSave)?;
    let matched = compare(&held.verified.binding, source, setup.generation)?;
    if matched.claim != expected.claim || !matched.accepts(&positions) {
        return Err(Failure::OriginalSave);
    }
    let mut request = Some((operation, expected.predecessor, positions));
    let mut response = PassageAppend::Uncertain;
    consent
        .reserve(&mut || {
            require(consent.current())?;
            held.source_current(source, true)?;
            // Drain the earlier passive watches with the new originals already
            // held. Never re-open a second database handle under writer exclusion.
            require(expected.seal.current())?;
            let intact = || consent.current() && source.physical_current(&owner).is_ok();
            response = append_required_passages(
                &owner,
                (&child_witnesses(inspection), setup.generation),
                &matched.claim,
                request.take().ok_or(Unconfirmed)?,
                &intact,
                |live, commit| match proof.with_unchanged_materials(
                    &owner,
                    source.version().binding(),
                    live,
                    commit,
                ) {
                    Ok(outcome) => outcome,
                    Err(OriginalHoldError::Refused) => PassageAppend::Refused,
                    Err(OriginalHoldError::Uncertain) => PassageAppend::Uncertain,
                },
            );
            Ok(())
        })
        .map_err(|_| Failure::Inspection)?;
    match response {
        PassageAppend::Confirmed(result) => Ok(result),
        PassageAppend::Refused | PassageAppend::Uncertain => Err(Failure::Inspection),
    }
}

pub(crate) fn save(
    root: &Path,
    lookup: &Lookup,
    expected: &Offer,
    operation: Uuid,
    positions: PassagePositions,
    consent: &dyn Consent,
) -> Result<Reading, Failure> {
    if !consent.current() || !expected.seal.current() {
        return Err(Failure::Workspace);
    }
    let held = Held::open(root, false).map_err(|_| Failure::Workspace)?;
    let original = &expected.seal.identity;
    if original.workspace != held.verified.binding
        || original.endpoint != held.verified.endpoint
        || original.lifecycle != held.verified.lifecycle
    {
        return Err(Failure::Workspace);
    }
    let source = held.read_source(lookup)?;
    if source.version().binding() != &expected.seal.binding {
        return Err(Failure::OriginalSave);
    }
    let result = append(
        &held,
        &source,
        expected,
        operation,
        positions.clone(),
        consent,
    );
    release_custody(held, &source).map_err(|_| Failure::Inspection)?;
    let committed = result?;
    // Only the exact submitted operation can certify a successful reply.
    // A competing correction is never silently adopted as ours.
    let returned = read(root, lookup, Some(operation), &|| consent.current())?;
    if returned.record.seal != expected.seal
        || returned.record.binding != expected.seal.binding
        || returned.matched.claim != expected.claim
        || committed.operation != operation
        || committed.positions != positions
        || committed.predecessor != expected.predecessor
        || returned.confirmation.as_ref() != Some(&committed)
    {
        return Err(Failure::Inspection);
    }
    Ok(returned)
}

/// Native intent for a first unpublished reservation. Tool authority is separate.
pub(crate) struct FirstPassageReservation {
    pub request: AdmissionRequest,
    pub attempt_id: Id,
    pub requested_configuration: Hash,
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "Only the isolated actor can request admission until publication and recovery are qualified"
    )
)]
pub(crate) fn reserve_confirmed(
    root: &Path,
    lookup: &Lookup,
    expected: &Reading,
    intent: FirstPassageReservation,
    consent: &dyn Consent,
) -> ReservationResult {
    use ReservationResult::*;
    let Some(commitment) = expected
        .inspection
        .as_ref()
        .and_then(|value| value.commitment().ok())
    else {
        return Refused;
    };
    if !consent.current()
        || !expected.record.seal.current()
        || intent.request.binding != expected.record.binding
        || !intent.request.valid()
        || intent.request.intent.predecessor().is_some()
    {
        return Refused;
    }
    let Ok(held) = Held::open(root, false) else {
        return Refused;
    };
    let original = &expected.record.seal.identity;
    if original.workspace != held.verified.binding
        || original.endpoint != held.verified.endpoint
        || original.lifecycle != held.verified.lifecycle
    {
        return Refused;
    }
    let Ok(source) = held.read_source(lookup) else {
        return Refused;
    };
    let Lifecycle::SetupSettled(setup, inspection) = &held.verified.lifecycle else {
        return Refused;
    };
    let result: Result<_, Unconfirmed> = (|| {
        require(source.version().binding() == &intent.request.binding)?;
        observe_custody_child(&held, inspection, false)?;
        let parent = || held.current();
        let owner = held.owner(&parent);
        let proof = source
            .prepare_first_reservation(&owner)
            .map_err(|_| Unconfirmed)?;
        let matched =
            compare(&held.verified.binding, &source, setup.generation).map_err(|_| Unconfirmed)?;
        require(matched.claim == expected.matched.claim)?;
        let mut outcome = Refused;
        let mut proposal = None;
        let mut intent = Some(intent);
        let guarded = consent.reserve(&mut || {
            require(consent.current())?;
            held.source_current(&source, true)?;
            require(expected.record.seal.current())?;
            let intent = intent.take().ok_or(Unconfirmed)?;
            let intact = || consent.current() && source.physical_current(&owner).is_ok();
            outcome = reserve_bound_first_child(
                &owner,
                (&child_witnesses(inspection), setup.generation),
                (source.version(), &matched),
                &proof,
                &intact,
                |lock| {
                    #[cfg(test)]
                    let commitment =
                        crate::saved_cv_inspection::native_custody::bound_reservation_actor::proposal_commitment(
                            &commitment,
                        );
                    let reservation = AdmissionReservation {
                        request: intent.request,
                        attempt_id: intent.attempt_id,
                        requested_configuration: intent.requested_configuration,
                        store_witness: Uuid::new_v4(),
                        first_snapshot: true,
                        lock,
                        passage_commitment: Some(commitment.clone()),
                    };
                    proposal = Some(reservation.clone());
                    reservation
                },
            );
            Ok(())
        });
        if guarded.is_err() && outcome != Refused {
            outcome = Uncertain;
        }
        Ok((outcome, proposal, guarded.is_ok()))
    })();
    let released = release_custody(held, &source);
    let Ok((outcome, proposal, _guarded)) = result else {
        return Refused;
    };
    if released.is_err() && outcome != Refused {
        return Uncertain;
    }
    #[cfg(test)]
    if outcome == Refused
        && _guarded
        && released.is_ok()
        && crate::saved_cv_inspection::native_custody::bound_reservation_actor::released_stale()
    {
        crate::saved_cv_inspection::native_custody::bound_reservation_actor::observe(
            "stale-comparison-released",
            proposal.as_ref(),
        );
    }
    if outcome != Confirmed {
        return outcome;
    }
    let Some(reservation) = proposal else {
        return Uncertain;
    };
    #[cfg(test)]
    if released.is_ok() {
        crate::saved_cv_inspection::native_custody::bound_reservation_actor::observe(
            "before-reply",
            Some(&reservation),
        );
    }
    let Ok(proof) = reservation.continuation() else {
        return Uncertain;
    };
    match check_bound_reservation(root, lookup, &proof, &|| consent.current()) {
        Ok(record) if record.seal.identity == *original => Confirmed,
        _ => Uncertain,
    }
}

/// An internal, exact continuation only. The ordinary command surface cannot call this.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "First snapshot publication has no ordinary command"
    )
)]
pub(crate) fn publish_confirmed_first(
    root: &Path,
    lookup: &Lookup,
    expected: &AdmissionContinuation,
    consent: &dyn Consent,
    #[cfg(test)] observe: &dyn Fn(&str, &AdmissionReservation),
) -> ReservationResult {
    use ReservationResult::*;
    let Ok(pending) = check_bound_reservation(root, lookup, expected, &|| consent.current()) else {
        return Refused;
    };
    let Some(reservation) = pending.unpublished_reservation() else {
        return Refused;
    };
    let Ok(held) = Held::open(root, false) else {
        return Refused;
    };
    let original = &pending.seal.identity;
    if original.workspace != held.verified.binding
        || original.endpoint != held.verified.endpoint
        || original.lifecycle != held.verified.lifecycle
    {
        return Refused;
    }
    let Ok(source) = held.read_source(lookup) else {
        return Refused;
    };
    let Lifecycle::SetupSettled(setup, inspection) = &held.verified.lifecycle else {
        return Refused;
    };
    let mut outcome = Refused;
    let prepared = (|| {
        require(source.version().binding() == &reservation.request.binding)?;
        observe_custody_child(&held, inspection, false)?;
        let parent = || held.current();
        let owner = held.owner(&parent);
        let source_proof = source
            .prepare_first_reservation(&owner)
            .map_err(|_| Unconfirmed)?;
        let matched =
            compare(&held.verified.binding, &source, setup.generation).map_err(|_| Unconfirmed)?;
        let mut unused = Some(());
        consent.reserve(&mut || {
            unused.take().ok_or(Unconfirmed)?;
            require(consent.current() && pending.seal.current())?;
            held.source_current(&source, true)?;
            let intact = || consent.current() && source.physical_current(&owner).is_ok();
            outcome = publish_bound_first_child(
                &owner,
                (&child_witnesses(inspection), setup.generation),
                (source.version(), &matched),
                &source_proof,
                &reservation,
                &intact,
                #[cfg(test)]
                observe,
            );
            Ok(())
        })
    })();
    let released = release_custody(held, &source);
    if outcome == Refused {
        return Refused;
    }
    if prepared.is_err() || released.is_err() || outcome != Confirmed {
        return Uncertain;
    }
    #[cfg(test)]
    observe("publication-before-reply", &reservation);
    match check(root, lookup, &|| consent.current()) {
        Ok(record)
            if record.seal.identity == *original
                && record.recorded_reservation() == Some(reservation)
                && record.seal.current() =>
        {
            Confirmed
        }
        _ => Uncertain,
    }
}

#[cfg(target_arch = "aarch64")]
use crate::saved_cv_inspection::installed_toolchain::Selection;

/// A private, non-cloneable permit tied to the exact original admitted request.
#[cfg_attr(
    not(any(test, target_arch = "aarch64")),
    expect(dead_code, reason = "This target has no installed converter")
)]
pub(crate) struct LaunchPermit {
    #[cfg(target_arch = "aarch64")]
    selection: Option<Arc<Selection>>,
    #[cfg(target_arch = "aarch64")]
    reference: String,
    reservation: AdmissionReservation,
    seal: ParentSeal,
}

#[cfg(any(test, target_arch = "aarch64"))]
impl LaunchPermit {
    #[cfg(target_arch = "aarch64")]
    pub(crate) fn installed(&self) -> Option<Arc<Selection>> {
        self.selection.clone()
    }

    pub(crate) fn reservation(&self) -> &AdmissionReservation {
        &self.reservation
    }

    pub(crate) fn current(&self) -> bool {
        self.seal.current()
    }

    #[cfg(target_arch = "aarch64")]
    pub(crate) fn reopen(
        &self,
        root: &Path,
        lookup: &Lookup,
        current: &dyn Fn() -> bool,
    ) -> Result<Record, Unconfirmed> {
        require(
            self.current()
                && current()
                && lookup.reference_identity().map_err(|_| Unconfirmed)? == self.reference,
        )?;
        let reopened = check(root, lookup, current).map_err(|_| Unconfirmed)?;
        require(reopened.seal.identity == self.seal.identity && reopened.seal.current())?;
        let same = {
            let original = self.seal.released.lock().map_err(|_| Unconfirmed)?;
            let fresh = reopened.seal.released.lock().map_err(|_| Unconfirmed)?;
            original.evidence == fresh.evidence
        };
        require(same && self.current() && current())?;
        Ok(reopened)
    }

    #[cfg(target_arch = "aarch64")]
    fn read_passages(&self) -> Result<InspectionPassageEvidence, Unconfirmed> {
        require(self.current())?;
        let released = self.seal.released.lock().map_err(|_| Unconfirmed)?;
        let CheckEvidence::Settled(SettledInspection::Recorded(record)) = &released.evidence else {
            return Err(Unconfirmed);
        };
        require(
            record.is_launch_claimed()
                && !record.has_verified_result()
                && record.reservation() == self.reservation(),
        )?;
        Ok(record.passages.clone())
    }

    #[cfg(target_arch = "aarch64")]
    pub(crate) fn installed_passages(&self) -> Result<InspectionPassageEvidence, Unconfirmed> {
        require(self.selection.is_some())?;
        self.read_passages()
    }

    #[cfg(all(test, target_arch = "aarch64"))]
    pub(crate) fn controlled_passages(&self) -> Result<InspectionPassageEvidence, Unconfirmed> {
        require(self.selection.is_none())?;
        self.read_passages()
    }

    #[cfg(all(test, target_arch = "aarch64"))]
    pub(crate) fn controlled_source(
        &self,
        root: &Path,
        lookup: &Lookup,
    ) -> Result<OriginalObservation, Unconfirmed> {
        require(self.selection.is_none())?;
        self.read_original(root, lookup, &|| true)
    }

    #[cfg(target_arch = "aarch64")]
    pub(crate) fn installed_source(
        &self,
        root: &Path,
        lookup: &Lookup,
        current: &dyn Fn() -> bool,
    ) -> Result<OriginalObservation, Unconfirmed> {
        require(self.selection.is_some())?;
        self.read_original(root, lookup, current)
    }

    #[cfg(target_arch = "aarch64")]
    fn read_original(
        &self,
        root: &Path,
        lookup: &Lookup,
        current: &dyn Fn() -> bool,
    ) -> Result<OriginalObservation, Unconfirmed> {
        self.reopen(root, lookup, current)?;
        let held = Held::open(root, false).map_err(|_| Unconfirmed)?;
        let source = held.read_source(lookup).map_err(|_| Unconfirmed)?;
        let exact = source.version().binding() == &self.reservation.request.binding
            && held.verified.binding == self.seal.identity.workspace
            && held.verified.endpoint == self.seal.identity.endpoint
            && held.verified.lifecycle == self.seal.identity.lifecycle
            && held.source_current(&source, true).is_ok();
        release_custody(held, &source)?;
        require(exact && self.current() && current())?;
        Ok(source)
    }

    #[cfg(test)]
    pub(crate) fn spend<T>(
        self,
        count: impl FnOnce(&AdmissionReservation) -> T,
    ) -> Result<T, Unconfirmed> {
        require(self.current())?;
        Ok(count(self.reservation()))
    }
}

/// Keep the same cancellation signal from preflight through the durable claim.
#[cfg(target_arch = "aarch64")]
struct InstalledConsent<'a> {
    owner: &'a dyn Consent,
    interrupted: &'a std::sync::atomic::AtomicBool,
}

#[cfg(target_arch = "aarch64")]
impl Consent for InstalledConsent<'_> {
    fn current(&self) -> bool {
        !self.interrupted.load(std::sync::atomic::Ordering::Acquire) && self.owner.current()
    }

    fn reserve(
        &self,
        write: &mut dyn FnMut() -> Result<(), Unconfirmed>,
    ) -> Result<(), Unconfirmed> {
        require(self.current())?;
        self.owner.reserve(&mut || {
            require(self.current())?;
            write()
        })
    }
}

#[cfg(all(test, target_arch = "aarch64"))]
#[test]
fn an_interruption_before_or_during_admission_blocks_the_installed_claim() {
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Owner<'a> {
        interrupted: &'a AtomicBool,
        during: bool,
        allowed: bool,
    }

    impl Consent for Owner<'_> {
        fn current(&self) -> bool {
            self.allowed
        }

        fn reserve(
            &self,
            write: &mut dyn FnMut() -> Result<(), Unconfirmed>,
        ) -> Result<(), Unconfirmed> {
            if self.during {
                self.interrupted.store(true, Ordering::Release);
            }
            write()
        }
    }

    for (before, during, allowed, expected) in [
        (false, false, true, true),
        (true, false, true, false),
        (false, true, true, false),
        (false, false, false, false),
    ] {
        let interrupted = AtomicBool::new(before);
        let owner = Owner {
            interrupted: &interrupted,
            during,
            allowed,
        };
        let consent = InstalledConsent {
            owner: &owner,
            interrupted: &interrupted,
        };
        let mut writes = 0;
        let outcome = consent.reserve(&mut || {
            writes += 1;
            Ok(())
        });
        assert_eq!(outcome.is_ok(), expected);
        assert_eq!(writes, u32::from(expected));
    }
}

/// A recorded request is the only accepted predecessor. There is deliberately
/// no desktop entry until installed qualification and review are complete.
#[cfg(target_arch = "aarch64")]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "Ordinary Start is not yet available")
)]
pub(crate) fn publish_installed_original(
    root: &Path,
    lookup: &Lookup,
    expected: &Record,
    owner: &dyn Consent,
    interrupted: &std::sync::atomic::AtomicBool,
    #[cfg(test)] trace: &dyn Fn(&str),
    #[cfg(test)] observe: crate::saved_cv_inspection::controlled_render::Observer<'_>,
) -> Result<
    crate::saved_cv_inspection::contract::PageSet,
    crate::saved_cv_inspection::controlled_render::Failure,
> {
    use crate::saved_cv_inspection::controlled_render::{self, Failure as WorkerFailure};
    let consent = InstalledConsent { owner, interrupted };
    if !consent.current() || expected.state != Status::Recorded || !expected.seal.current() {
        return Err(WorkerFailure::custody());
    }
    let selection = Arc::new(Selection::installed().map_err(|_| WorkerFailure::custody())?);
    let configuration =
        LaunchConfiguration::for_installed(&selection).ok_or_else(WorkerFailure::custody)?;
    let permit = claim_confirmed_launch(
        root,
        lookup,
        expected,
        &configuration,
        &consent,
        #[cfg(test)]
        trace,
    )
    .map_err(|_| WorkerFailure::custody())?;
    if !consent.current()
        || !permit
            .installed()
            .is_some_and(|held| Arc::ptr_eq(&held, &selection))
    {
        return Err(WorkerFailure::custody());
    }
    #[cfg(test)]
    {
        controlled_render::render_installed_observed(
            permit,
            root,
            lookup,
            interrupted,
            &|| consent.current(),
            observe,
        )
    }
    #[cfg(not(test))]
    controlled_render::render_installed(permit, root, lookup, interrupted, &|| consent.current())
}

/// The only issuing path. Cold Check can verify a claimed record but cannot
/// mint this permit. Any effect followed by a failed reply remains consumed.
#[cfg_attr(
    not(any(test, target_arch = "aarch64")),
    expect(dead_code, reason = "This target has no installed converter")
)]
pub(crate) fn claim_confirmed_launch(
    root: &Path,
    lookup: &Lookup,
    expected: &Record,
    configuration: &LaunchConfiguration<'_>,
    consent: &dyn Consent,
    #[cfg(test)] observe: &dyn Fn(&str),
) -> Result<LaunchPermit, Unconfirmed> {
    #[cfg(target_arch = "aarch64")]
    let reference = lookup.reference_identity().map_err(|_| Unconfirmed)?;
    let extract = |record: &Record| {
        let released = record.seal.released.lock().map_err(|_| Unconfirmed)?;
        let CheckEvidence::Settled(SettledInspection::Recorded(proof)) = &released.evidence else {
            return Err(Unconfirmed);
        };
        Ok((**proof).clone())
    };
    require(expected.seal.current() && consent.current())?;
    let original = extract(expected)?;
    require(!original.is_launch_claimed() && configuration.confirms(original.reservation()))?;
    let pending = check(root, lookup, &|| consent.current()).map_err(|_| Unconfirmed)?;
    require(pending.seal.identity == expected.seal.identity && extract(&pending)? == original)?;
    let held = Held::open(root, false).map_err(|_| Unconfirmed)?;
    let mut claimed = None;
    let prepared = (|| {
        let identity = &pending.seal.identity;
        require(
            identity.workspace == held.verified.binding
                && identity.endpoint == held.verified.endpoint
                && identity.lifecycle == held.verified.lifecycle,
        )?;
        let source = held.read_source(lookup).map_err(|_| Unconfirmed)?;
        let result = (|| {
            let Lifecycle::SetupSettled(setup, inspection) = &held.verified.lifecycle else {
                return Err(Unconfirmed);
            };
            require(source.version().binding() == &original.reservation().request.binding)?;
            observe_custody_child(&held, inspection, false)?;
            let parent = || held.current();
            let owner = held.owner(&parent);
            let source_proof = source
                .prepare_first_reservation(&owner)
                .map_err(|_| Unconfirmed)?;
            let matched = compare(&held.verified.binding, &source, setup.generation)
                .map_err(|_| Unconfirmed)?;
            let mut once = Some(());
            consent.reserve(&mut || {
                once.take().ok_or(Unconfirmed)?;
                require(consent.current() && pending.seal.current())?;
                held.source_current(&source, true)?;
                let intact = || consent.current() && source.physical_current(&owner).is_ok();
                claimed = Some(
                    claim_recorded_child(
                        &owner,
                        (source.version(), &matched),
                        &source_proof,
                        &original,
                        configuration,
                        &intact,
                        #[cfg(test)]
                        observe,
                    )
                    .map_err(|_| Unconfirmed)?,
                );
                Ok(())
            })?;
            require(once.is_none())
        })();
        let released = release_custody(held, &source);
        result.and(released)
    })();
    prepared?;
    let claimed = claimed.ok_or(Unconfirmed)?;
    #[cfg(test)]
    observe("launch-released-before-reply");
    let cold = check(root, lookup, &|| consent.current()).map_err(|_| Unconfirmed)?;
    require(
        cold.seal.identity == expected.seal.identity
            && extract(&cold)? == claimed
            && claimed.is_launch_claimed()
            && configuration.confirms(claimed.reservation())
            && cold.seal.current()
            && consent.current(),
    )?;
    Ok(LaunchPermit {
        #[cfg(target_arch = "aarch64")]
        reference,
        #[cfg(target_arch = "aarch64")]
        selection: configuration.installed(),
        reservation: claimed.reservation().clone(),
        seal: cold.seal,
    })
}

#[cfg(test)]
pub(crate) fn qualify_bound_publication(
    root: &Path,
    lookup: &Lookup,
    expected: &AdmissionContinuation,
    consent: &dyn Consent,
    observe: &dyn Fn(&str, &AdmissionReservation),
) -> ReservationResult {
    if super::super::require_disposable_publication_account().is_err() {
        return ReservationResult::Refused;
    }
    publish_confirmed_first(root, lookup, expected, consent, observe)
}

#[cfg(test)]
pub(crate) fn qualify_recorded_reservation(
    root: &Path,
    lookup: &Lookup,
) -> Result<SettledInspection, Failure> {
    super::super::require_disposable_publication_account().map_err(|_| Failure::Workspace)?;
    let record = check(root, lookup, &|| true)?;
    if record.state != Status::Recorded || !record.seal.current() {
        return Err(Failure::Inspection);
    }
    let released = record
        .seal
        .released
        .lock()
        .map_err(|_| Failure::Inspection)?;
    match &released.evidence {
        CheckEvidence::Settled(proof @ SettledInspection::Recorded(_)) => Ok(proof.clone()),
        _ => Err(Failure::Inspection),
    }
}
