//! Reserve one native-chosen directory under the verified application data
//! parent. The independent account control retains the reservation and original
//! child witness across restarts. A directory name can never recover a child.
use super::super::company_lifecycle::{
    CompanyContext, ExistingPreparation, read_existing_preparation,
};
use super::super::registry::{OriginalRegistryPair, RecordedPair};
use super::*;
use crate::applicant_enrollment_review::ApplicantReviewPresentation;
use crate::recorded_object::RecordedObject;
use crate::saved_goal_entries::{
    ApplicantContinuity, ApplicantSelection, CompanyWritingRoot, HeldApplicantSelection,
    Unavailable, VisitCheck, VisitParts,
};
use private_sqlite::{PreparedPairCustody, PreparedPairResult, PreparedPairUse};
use std::os::unix::fs::OpenOptionsExt;

mod company_writer;
pub(super) use company_writer::restore_stopped_follow_records;
#[cfg(test)]
pub(crate) use company_writer::write_company_follow;
pub(crate) use company_writer::{
    ApplicationHistoryWrite, DraftWrite, PriorityWrite, ReviewedPageReader, StoppedFollow,
};
pub(crate) use company_writer::{with_original_company_writer, with_original_source_writer};

const REGISTRY_SIDECARS: &[&CStr] = &[
    c"applicant-registry.sqlite3-wal",
    c"applicant-registry.sqlite3-shm",
];

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum AllocationPoint {
    BeforeCreate,
    Started,
    Created,
    Durable,
}

fn held_child(parent: &File, name: &CStr) -> Result<Option<File>, Unconfirmed> {
    match open_child(parent, name, DIRECTORY) {
        Ok(child) => {
            require_owner_only(&child, true)?;
            Ok(Some(child))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(Unconfirmed),
    }
}

fn require_empty(child: &File) -> Result<(), Unconfirmed> {
    if std::fs::read_dir(descriptor_path(child))?.next().is_some() {
        return Err(Unconfirmed);
    }
    Ok(())
}

struct AllocatedWorkspace<'a> {
    control: &'a HeldControl<'a>,
    child: File,
    name: CString,
    origin: ControlOrigin,
}

impl HeldPreparation for AllocatedWorkspace<'_> {
    fn authorized_context(&self) -> [u8; 16] {
        self.control.authorized_context()
    }
    fn objects(&self) -> HeldObjects<'_> {
        HeldObjects {
            workspace: &self.child,
            origin: &self.origin,
            ..self.control.objects()
        }
    }
    fn registry_record_offset(&self, records: &[Record]) -> Result<usize, Unconfirmed> {
        match records {
            [
                Record::WorkspaceReserved {
                    version: 1,
                    parent_origin,
                    reviewed,
                    child,
                },
                Record::CreatingWorkspace,
                Record::WorkspaceDurable { original },
                ..,
            ] if parent_origin == &self.control.original.origin
                && reviewed == &self.control.original.reviewed
                && Some(*child) == self.control.original.child_reservation
                && original == &self.origin.workspace =>
            {
                Ok(3)
            }
            _ => Err(Unconfirmed),
        }
    }
    fn still_current(&self) -> bool {
        self.control.still_current()
            && held_child(self.control.review.workspace(), &self.name)
                .ok()
                .flatten()
                .is_some_and(|f| self.origin.workspace.rejoin(&f, true).is_ok())
            && self.origin.workspace.rejoin(&self.child, true).is_ok()
    }
    fn can_release(&self) -> bool {
        self.control.can_release() && self.still_current()
    }
    fn watch_prepared_registry(&self, file: &File) -> Result<(), Unconfirmed> {
        self.control.watch_prepared_registry(file)
    }
    fn watch_prepared_journal(&self, file: &File) -> Result<(), Unconfirmed> {
        self.control.watch_prepared_journal(file)
    }
    fn admit_effect(
        &self,
        effect: ProvisionalEffect,
        prior_registry: Option<&PreparedLeaf>,
    ) -> Result<Box<dyn ProvisionalEffectCustody + '_>, Unconfirmed> {
        let admitted = self.control.admit_original_effect(
            effect,
            Some((&self.child, &self.origin.workspace)),
            prior_registry,
        )?;
        if !self.still_current() {
            return Err(Unconfirmed);
        }
        verify(&self.objects())?;
        Ok(admitted)
    }
}

fn create_child(
    outer: &HeldControl<'_>,
    log: &mut File,
    name: &CStr,
    observe: &mut impl FnMut(AllocationPoint),
) -> Result<(File, ObjectWitness), Unconfirmed> {
    let parent = outer.review.workspace();
    observe(AllocationPoint::BeforeCreate);
    let mut creation = continuity::ExpectedDirectoryCreation::observe(parent, name)?;
    let _admitted = outer.admit_effect(ProvisionalEffect::CreateRegistryWorkspace, None)?;
    if held_child(parent, name)?.is_some() {
        return Err(Unconfirmed);
    }
    append_record(log, &Record::CreatingWorkspace)?;
    if !outer.can_release() {
        return Err(Unconfirmed);
    }
    observe(AllocationPoint::Started);
    if unsafe { libc::mkdirat(parent.as_raw_fd(), name.as_ptr(), 0o700) } != 0 {
        return Err(Unconfirmed);
    }
    let child = open_child(parent, name, DIRECTORY)?;
    let original = ObjectWitness::original(&child, true)?;
    outer.review.observe_original(&child, false)?;
    creation.confirm()?;
    require_empty(&child)?;
    child.sync_all()?;
    parent.sync_all()?;
    observe(AllocationPoint::Created);
    let current = held_child(parent, name)?.ok_or(Unconfirmed)?;
    if ObjectWitness::original(&current, true)? != original {
        return Err(Unconfirmed);
    }
    append_record(
        log,
        &Record::WorkspaceDurable {
            original: original.clone(),
        },
    )?;
    observe(AllocationPoint::Durable);
    Ok((child, original))
}

pub(super) fn reserved_name(original: &PublishedControl) -> Result<CString, Unconfirmed> {
    let child = original.child_reservation.ok_or(Unconfirmed)?;
    CString::new(format!(
        "applicant-registry-{}",
        uuid::Uuid::from_bytes(child).simple()
    ))
    .map_err(|_| Unconfirmed)
}

pub(super) fn perform(
    outer: &HeldControl<'_>,
    action: Action,
    observe: impl FnMut(AllocationPoint),
) -> Result<PreparationStatus, Unconfirmed> {
    perform_observed(outer, action, observe, |_| {})
}
pub(super) fn perform_observed(
    outer: &HeldControl<'_>,
    action: Action,
    observe: impl FnMut(AllocationPoint),
    leaf: impl FnMut(Cut),
) -> Result<PreparationStatus, Unconfirmed> {
    perform_allocation(outer, action, false, observe, leaf, |_, _, _| Ok(()))
}

#[cfg(test)]
pub(super) fn prepare_named_fresh_pair(
    outer: &HeldControl<'_>,
    observe: impl FnMut(Cut),
) -> Result<PreparationStatus, Unconfirmed> {
    prepare_named_with_pair(outer, observe, |_, _, _| Ok(()))
}

struct FreshRegistryLeaves {
    main: PreparedLeaf,
    journal: PreparedLeaf,
    records: [Record; 8],
}

fn prepare_named_with_pair(
    outer: &HeldControl<'_>,
    observe: impl FnMut(Cut),
    complete: impl FnOnce(
        &AllocatedWorkspace<'_>,
        &mut File,
        FreshRegistryLeaves,
    ) -> Result<(), Unconfirmed>,
) -> Result<PreparationStatus, Unconfirmed> {
    if !outer.fresh || outer.original.version != 2 || !outer.can_release() {
        return Err(Unconfirmed);
    }
    perform_allocation(outer, Action::Confirm, true, |_| {}, observe, complete)
}

fn perform_allocation(
    outer: &HeldControl<'_>,
    action: Action,
    prepare_fresh_pair: bool,
    mut observe: impl FnMut(AllocationPoint),
    leaf: impl FnMut(Cut),
    complete: impl FnOnce(
        &AllocatedWorkspace<'_>,
        &mut File,
        FreshRegistryLeaves,
    ) -> Result<(), Unconfirmed>,
) -> Result<PreparationStatus, Unconfirmed> {
    let parent = outer.data_parent.as_ref().ok_or(Unconfirmed)?;
    let child_id = outer.original.child_reservation.ok_or(Unconfirmed)?;
    let name = reserved_name(&outer.original)?;
    let mut log = OpenOptions::new()
        .read(true)
        .append(action != Action::Check)
        .open(descriptor_path(&outer.control))?;
    let lock = if action == Action::Check {
        libc::LOCK_SH
    } else {
        libc::LOCK_EX
    };
    if unsafe { libc::flock(log.as_raw_fd(), lock | libc::LOCK_NB) } != 0 || !outer.still_current()
    {
        return Err(Unconfirmed);
    }
    outer.original.origin.control.rejoin(&log, false)?;
    verify(&outer.objects())?;
    let records = history(&mut log)?;
    let Some((
        Record::WorkspaceReserved {
            version: 1,
            parent_origin,
            reviewed,
            child,
        },
        rest,
    )) = records.split_first()
    else {
        return Err(Unconfirmed);
    };
    if parent_origin != &outer.original.origin
        || reviewed != &outer.original.reviewed
        || *child != child_id
        || !parent_origin.workspace.is_same_object(&parent.original)
        || (prepare_fresh_pair && !rest.is_empty())
    {
        return Err(Unconfirmed);
    }
    let deliberate = action == Action::Continue || (action == Action::Confirm && outer.fresh);
    let (child, witness) = match rest {
        [] => {
            if held_child(parent.path.last(), &name)?.is_some() {
                return Err(Unconfirmed);
            }
            if !deliberate {
                return Ok(PreparationStatus::OriginalWorkspaceReserved);
            }
            create_child(outer, &mut log, &name, &mut observe)?
        }
        [
            Record::CreatingWorkspace,
            Record::WorkspaceDurable { original },
            ..,
        ] => {
            let child = held_child(parent.path.last(), &name)?.ok_or(Unconfirmed)?;
            original.rejoin(&child, true)?;
            (child, original.clone())
        }
        _ => return Err(Unconfirmed),
    };
    let child_origin = ControlOrigin {
        workspace: witness,
        ..outer.original.origin.clone()
    };
    let held = AllocatedWorkspace {
        control: outer,
        child,
        name,
        origin: child_origin,
    };
    if prepare_fresh_pair {
        require_empty(&held.child)?;
        // The extra workspace records are already durable. The pair preparer
        // writes its own reservation on this same exclusive log description.
        let outcome = prepare_locked_with_created_leaves(
            &held,
            Action::Confirm,
            &mut log,
            leaf,
            |control, main, journal| {
                let pair = verify_fresh_pair(&held, control, main, journal)?;
                complete(&held, control, pair)
            },
        )?;
        if outcome != PreparationStatus::OriginalPairCreated {
            return Err(Unconfirmed);
        }
        return Ok(outcome);
    }
    let needs_registry_reservation = rest.is_empty() || rest.len() == 2;
    if needs_registry_reservation {
        require_empty(&held.child)?;
        if !deliberate {
            return Ok(PreparationStatus::OriginalWorkspaceCreated);
        }
        let _admitted = held.admit_effect(ProvisionalEffect::Reserve, None)?;
        require_empty(&held.child)?;
        append_record(
            &mut log,
            &Record::Reserved {
                version: 1,
                origin: held.origin.clone(),
                reviewed: outer.original.reviewed.clone(),
            },
        )?;
    }
    // The existing writer takes its own independent lock. It validates the
    // exact allocation prefix again and operates only on the held child.
    drop(log);
    let next = if needs_registry_reservation {
        Action::Check
    } else {
        action
    };
    let status = prepare(&held, next, leaf)?;
    if !held.can_release() {
        return Err(Unconfirmed);
    }
    Ok(status)
}

fn verify_fresh_pair(
    held: &AllocatedWorkspace<'_>,
    control: &mut File,
    main: PreparedLeaf,
    journal: PreparedLeaf,
) -> Result<FreshRegistryLeaves, Unconfirmed> {
    let original = &held.control.original;
    let expected = [
        Record::WorkspaceReserved {
            version: 1,
            parent_origin: original.origin.clone(),
            reviewed: original.reviewed.clone(),
            child: original.child_reservation.ok_or(Unconfirmed)?,
        },
        Record::CreatingWorkspace,
        Record::WorkspaceDurable {
            original: held.origin.workspace.clone(),
        },
        Record::Reserved {
            version: 1,
            origin: held.origin.clone(),
            reviewed: original.reviewed.clone(),
        },
        Record::CreatingRegistry,
        Record::RegistryDurable {
            original: main.original.clone(),
        },
        Record::CreatingJournal,
        Record::JournalDurable {
            original: journal.original.clone(),
        },
    ];
    control.rewind()?;
    if history(control)? != expected {
        return Err(Unconfirmed);
    }
    for (name, leaf) in [(REGISTRY, &main), (JOURNAL, &journal)] {
        leaf.verify_named(&held.child, name)?;
        if leaf.file.metadata()?.len() != 0 {
            return Err(Unconfirmed);
        }
    }
    for sidecar in [
        c"applicant-registry.sqlite3-wal",
        c"applicant-registry.sqlite3-shm",
    ] {
        if observed_leaf(&held.child, sidecar)?.is_some() {
            return Err(Unconfirmed);
        }
    }
    if !held.can_release() {
        return Err(Unconfirmed);
    }
    Ok(FreshRegistryLeaves {
        main,
        journal,
        records: expected,
    })
}

pub(super) fn enroll_named_fresh_pair(
    outer: &HeldControl<'_>,
    content: &PreparedRegistryContent,
    presentation: &ApplicantReviewPresentation,
    mut observe: impl FnMut(Cut),
    retain_root: impl FnOnce(Uuid, File) -> Result<(), Unconfirmed>,
) -> Result<SettledNamedEnrollment, Unconfirmed> {
    let mut enrolled = None;
    let observe = std::cell::RefCell::new(&mut observe);
    prepare_named_with_pair(
        outer,
        |cut| (observe.borrow_mut())(cut),
        |workspace, log, pair| {
            let held = PreparedRegistryWrite::admit(workspace, log, pair, content)?;
            let pair = held.pair()?;
            let review = outer.review.as_ref();
            {
                let _admitted = review.hold_named_storage_effect().ok_or(Unconfirmed)?;
                committed(pair.initialize(&held))?;
            }
            let reserved = {
                let _admitted = review.hold_named_storage_effect().ok_or(Unconfirmed)?;
                committed(pair.reserve_writing_namespace(
                    &held,
                    &outer.original.origin.owner,
                    &outer.original.reviewed,
                ))?
            };
            let writing_id = reserved.child_id();
            let created = {
                let _admitted = review.hold_named_storage_effect().ok_or(Unconfirmed)?;
                committed(pair.create_writing_namespace(&held, &held.read_journal, reserved))?
            };
            retain_root(writing_id, created.directory().try_clone()?)?;
            (observe.borrow_mut())(Cut::BeforeBindingAdmission);
            let receipt = {
                let _admitted = review.hold_named_storage_effect().ok_or(Unconfirmed)?;
                (observe.borrow_mut())(Cut::BindingAdmitted);
                committed(pair.commit_enrollment(
                    &held,
                    &created,
                    &presentation.display_name,
                    &presentation.workspace_code,
                ))?
            };
            let preparation_digest = held.preparation_digest().ok();
            let publication = preparation_digest.and_then(|preparation_digest| {
                settlement::publish(
                    outer,
                    settlement::OriginalEnrollment {
                        presentation: presentation.review_id,
                        preparation_digest,
                        writing_child: writing_id,
                        writing_original: created.original().clone(),
                        receipt: receipt.clone(),
                    },
                    || created.original_is_current(&held, pair.workspace),
                    |cut| (observe.borrow_mut())(cut),
                )
                .ok()
            });
            enrolled = Some(SettledNamedEnrollment {
                receipt,
                preparation_digest,
                publication,
            });
            Ok(())
        },
    )?;
    enrolled.ok_or(Unconfirmed)
}

pub(super) fn read_named_receipt(
    outer: &HeldControl<'_>,
    writing_id: Uuid,
    writing_root: &File,
    presentation: &ApplicantReviewPresentation,
    settled: &SettledNamedEnrollment,
) -> Result<PendingNamedReceipt, Unconfirmed> {
    let control_names = AbsentReadNames::observe(outer.path.last(), &[PENDING])?;
    let original = PreparedRegistryRead::admit(outer)?;
    if let Some(expected) = settled.preparation_digest {
        if original.preparation.prefix_digest != expected {
            return Err(Unconfirmed);
        }
    } else if settled.publication.is_some() {
        return Err(Unconfirmed);
    }
    if let Some(independent) = original.extension_settlement.as_ref() {
        let evidence = independent.evidence();
        if !settled
            .publication
            .as_ref()
            .is_some_and(|known| known.matches(outer.path.last()))
            || evidence.receipt != settled.receipt
            || evidence.writing_child != writing_id
            || ObjectWitness::original(writing_root, true)? != evidence.writing_original
        {
            return Err(Unconfirmed);
        }
    }
    let reviewed = &outer.original.reviewed;
    let operation = super::super::registry::OwnedOperation {
        operation: Uuid::from_bytes(reviewed.operation),
        owner: &outer.original.origin.owner,
        intent: &reviewed.intent_digest,
        applicant: Uuid::from_bytes(reviewed.applicant),
    };
    let receipt = original
        .pair()?
        .read_first_enrollment(
            &original,
            &operation,
            writing_id,
            writing_root,
            (&presentation.display_name, &presentation.workspace_code),
        )
        .map_err(|_| Unconfirmed)?;
    if receipt != settled.receipt {
        return Err(Unconfirmed);
    }
    let publication = settled
        .publication
        .as_ref()
        .and_then(|publication| publication.matching_continuity(outer.path.last()));
    if !original.current() || !control_names.current() {
        return Err(Unconfirmed);
    }
    Ok(PendingNamedReceipt {
        receipt,
        registry: original.continuity.clone(),
        control_names,
        registry_names: original.registry_names.clone(),
        publication,
        extension_settlement: original
            .extension_settlement
            .as_ref()
            .map(settlement::HeldSettlement::continuity),
    })
}

pub(super) fn read_returning<T>(
    outer: &HeldControl<'_>,
    settlement: &settlement::HeldSettlement,
    control_names: &AbsentReadNames,
    project: impl FnOnce(ReturningSnapshot) -> T,
) -> Result<T, Unconfirmed> {
    let read = PreparedRegistryRead::admit(outer)?;
    let evidence = settlement.evidence();
    if read.preparation.prefix_digest != evidence.preparation_digest {
        return Err(Unconfirmed);
    }
    let pair = read.pair()?;
    let result = pair
        .read_returning_enrollment(
            &read,
            &outer.original.reviewed,
            evidence,
            |file| read.continuity.observe(file, false),
            false,
            None,
        )
        .map_err(|_| Unconfirmed)?;
    let current = || {
        let original_root =
            pair.open_writing_root(evidence.writing_child, &evidence.writing_original);
        let active_root = pair.open_writing_root(result.active_child, &result.active_root);
        original_root.is_ok() && active_root.is_ok() && read.current() && control_names.current()
    };
    if !current() {
        return Err(Unconfirmed);
    }
    let projected = project(ReturningSnapshot::new(
        result.presentation,
        evidence.receipt.clone(),
        result.active,
        settlement.identity().clone(),
    ));
    current().then_some(projected).ok_or(Unconfirmed)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DirectoryAccess {
    None,
    PersonalDecision,
    PersonalReport,
    CompanyShelf,
    CompanyReview,
    CompanyFollowCheck,
    OpenApplication,
    CompanyPriorities,
    SavedEmployerDecision,
    EmployerDecisionHistory,
    #[cfg(feature = "protected-employer-discovery")]
    EmployerApplicationHistory,
    #[cfg(feature = "protected-employer-discovery")]
    EmployerDiscovery,
    #[cfg(feature = "protected-employer-discovery")]
    CampaignApplication,
    #[cfg(feature = "protected-employer-discovery")]
    PersonalPublication,
}

impl DirectoryAccess {
    pub(super) fn exclusion(self) -> bool {
        #[cfg(feature = "protected-employer-discovery")]
        if self == Self::EmployerApplicationHistory {
            return true;
        }
        matches!(
            self,
            Self::SavedEmployerDecision | Self::EmployerDecisionHistory
        )
    }

    pub(super) fn exclusive_company(self) -> bool {
        self.exclusion() || matches!(self, Self::OpenApplication | Self::CompanyPriorities)
    }

    fn reads_company(self) -> bool {
        #[cfg(feature = "protected-employer-discovery")]
        if matches!(
            self,
            Self::EmployerDiscovery | Self::CampaignApplication | Self::EmployerApplicationHistory
        ) {
            return true;
        }
        matches!(
            self,
            Self::CompanyShelf
                | Self::CompanyReview
                | Self::CompanyFollowCheck
                | Self::OpenApplication
                | Self::CompanyPriorities
                | Self::SavedEmployerDecision
        )
    }
}

fn company_owner_binding(
    settlement: &settlement::HeldSettlement,
    registry: &PreparedRegistryRead<'_>,
) -> Result<super::super::company_consent::OwnerBinding, Unconfirmed> {
    let evidence = settlement.evidence();
    if registry.preparation.prefix_digest != evidence.preparation_digest {
        return Err(Unconfirmed);
    }
    let (original_control_digest, settlement_digest) = settlement.company_original_digests();
    let receipt = &evidence.receipt;
    Ok(super::super::company_consent::OwnerBinding {
        applicant: receipt.applicant_id,
        enrollment: receipt.enrollment_generation,
        selection: receipt.selection_generation,
        enrollment_operation: receipt.operation_id,
        original_control_digest,
        settlement_digest,
        registry_scope: registry.pair()?.identity()?,
        writing_child: evidence.writing_child,
    })
}

struct VerifiedFirstActive<'a> {
    profile: &'a File,
    workspace: &'a File,
    workspace_location: PathBuf,
    workspace_original: &'a ObjectWitness,
    root: &'a File,
    root_original: &'a ObjectWitness,
    root_name: String,
    receipt: EnrollmentReceipt,
    applicant_label: String,
    workspace_code: String,
    current: &'a dyn Fn() -> bool,
    route: &'a dyn Fn() -> bool,
    continuity: Arc<dyn ApplicantContinuity>,
    company_root: Option<CompanyWritingRoot<'a>>,
    company_owner: Option<super::super::company_consent::OwnerBinding>,
    #[cfg(feature = "protected-employer-discovery")]
    deferred_discovery: &'a crate::saved_goal_entries::DeferredDiscovery<'a>,
}

impl VerifiedFirstActive<'_> {
    fn selected(&self) -> ApplicantSelection {
        ApplicantSelection {
            applicant_id: self.receipt.applicant_id,
            enrollment_generation: self.receipt.enrollment_generation,
            selection_generation: self.receipt.selection_generation,
        }
    }
}

/// Keep the prepared-pair fence, writing directory, settlement and original
/// account/profile route alive during complete synchronous use. The registry
/// snapshot is closed before lending any access to the first active applicant.
fn with_verified_first_active<T>(
    outer: &HeldControl<'_>,
    settlement: &settlement::HeldSettlement,
    ancestry: &OriginalContinuity,
    control_names: &AbsentReadNames,
    access: DirectoryAccess,
    visit: impl FnOnce(VerifiedFirstActive<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    // Close the registry snapshot before lending the selected goal. Retain the
    // cooperating account, settlement and registry locks through the decision.
    let exclusive = access.exclusive_company();
    let _settlement_lock = exclusive.then(|| settlement.lock_exclusive()).transpose()?;
    #[cfg(feature = "protected-employer-discovery")]
    let _discovery_settlement_lock = matches!(
        access,
        DirectoryAccess::EmployerDiscovery
            | DirectoryAccess::CampaignApplication
            | DirectoryAccess::PersonalPublication
    )
    .then(|| settlement.lock_shared())
    .transpose()?;
    let read = if exclusive {
        PreparedRegistryRead::admit_original(outer, RegistryAccess::ExistingCompany)?
    } else {
        PreparedRegistryRead::admit(outer)?
    };
    let _registry_lock = exclusive.then(|| lock_original(&read.main)).transpose()?;
    let company_access = access.reads_company();
    let evidence = settlement.evidence();
    if read.preparation.prefix_digest != evidence.preparation_digest {
        return Err(Unconfirmed);
    }
    let pair = read.pair()?;
    let company_context = || {
        let (original_control_digest, settlement_digest) = settlement.company_original_digests();
        CompanyContext {
            lifecycle: read.preparation.lifecycle.as_ref(),
            prefix_digest: read.preparation.prefix_digest,
            original_control_digest,
            settlement_digest,
        }
    };
    let result = pair
        .read_returning_enrollment(
            &read,
            &outer.original.reviewed,
            evidence,
            |file| read.continuity.observe(file, false),
            true,
            company_access.then(company_context),
        )
        .map_err(|_| Unconfirmed)?;
    let root = pair.open_writing_root(evidence.writing_child, &evidence.writing_original)?;
    read.continuity.observe(&root, false)?;
    let profile = outer.data_parent.as_ref().ok_or(Unconfirmed)?;
    struct PendingPhysicalRead {
        originals: [OriginalContinuity; 4],
        required_absence: [AbsentReadNames; 2],
    }
    impl ApplicantContinuity for PendingPhysicalRead {
        fn current(&self) -> bool {
            self.originals.iter().all(OriginalContinuity::current)
                && self.required_absence.iter().all(AbsentReadNames::current)
        }
    }
    // These observations contain no account, registry or SQLite lock. They
    // only remember loss of physical proof across computation and release.
    let continuity = Arc::new(PendingPhysicalRead {
        originals: [
            ancestry.clone(),
            settlement.continuity(),
            profile.continuity.clone(),
            read.continuity.clone(),
        ],
        required_absence: [control_names.clone(), read.registry_names.clone()],
    });
    // The log may hold the company lifecycle after the enrollment's own records,
    // so it is compared with what this read found, not with the settled prefix.
    let log_at_read = preparation_digest(&read.control_log)?;
    // One complete verification of the original account route. A store guard
    // verifies it once before and once after its own facts.
    let route = || {
        read.current()
            && preparation_digest(&read.control_log).ok() == Some(log_at_read)
            && evidence.writing_original.rejoin(&root, true).is_ok()
            && pair
                .open_writing_root(evidence.writing_child, &evidence.writing_original)
                .is_ok()
            && control_names.current()
    };
    // Any other caller also has the reads of this route verified after them.
    let current = || route() && read.current() && control_names.current();
    let workspace_location = profile
        .location
        .join(read.allocated.name.to_str().map_err(|_| Unconfirmed)?);
    let writing_name = super::super::registry::writing_child_name(evidence.writing_child)?
        .into_string()
        .map_err(|_| Unconfirmed)?;
    let company_root = |attestation| {
        // A later qualified company writer may change the registry contents
        // or close its writable descriptors. The review retains the originals'
        // physical identity, while Check independently qualifies current contents.
        let physical = OriginalContinuity::new()?;
        for file in [
            &read.control_log,
            &read.allocated.child,
            &read.main,
            &read.journal,
            &root,
        ] {
            physical.observe(file, false)?;
        }
        let review_continuity = Arc::new(PendingPhysicalRead {
            originals: [
                ancestry.clone(),
                settlement.continuity(),
                profile.continuity.clone(),
                physical,
            ],
            required_absence: [control_names.clone(), read.registry_names.clone()],
        });
        if !review_continuity.current() {
            return Err(Unconfirmed);
        }
        Ok(CompanyWritingRoot {
            directory: &root,
            location: workspace_location.join(&writing_name),
            original: &evidence.writing_original,
            attestation,
            review_continuity,
        })
    };
    let company_root_at_selection = company_access
        .then(|| company_root(result.company))
        .transpose()?;
    let company_owner = company_access
        .then(|| company_owner_binding(settlement, &read))
        .transpose()?;
    #[cfg(feature = "protected-employer-discovery")]
    let deferred_discovery = |visit: &mut crate::saved_goal_entries::DeferredCompanyVisit<'_>| {
        // The original receipt check has finished. The existing anchored
        // registry can now qualify the company lifecycle for this same selection.
        let current_company = pair
            .read_returning_enrollment(
                &read,
                &outer.original.reviewed,
                evidence,
                |file| read.continuity.observe(file, false),
                true,
                Some(company_context()),
            )
            .map_err(|_| Unavailable)?;
        if current_company.active != evidence.receipt || !current() {
            return Err(Unavailable);
        }
        let company = company_root(current_company.company).map_err(|_| Unavailable)?;
        let enrollment = company_owner_binding(settlement, &read).map_err(|_| Unavailable)?;
        visit(&company, &enrollment)
    };
    let held = VerifiedFirstActive {
        profile: profile.original_directory(),
        workspace: &read.allocated.child,
        workspace_location: workspace_location.clone(),
        workspace_original: &read.allocated.origin.workspace,
        root: &root,
        root_original: &evidence.writing_original,
        root_name: writing_name.clone(),
        receipt: result.active,
        applicant_label: result.presentation.display_name,
        workspace_code: result.presentation.workspace_code,
        current: &current,
        route: &route,
        continuity,
        company_root: company_root_at_selection,
        company_owner,
        #[cfg(feature = "protected-employer-discovery")]
        deferred_discovery: &deferred_discovery,
    };
    if !current() {
        return Err(Unconfirmed);
    }
    let outcome = visit(held);
    if !current() {
        return Err(Unconfirmed);
    }
    outcome
}

pub(super) fn with_first_active(
    outer: &HeldControl<'_>,
    settlement: &settlement::HeldSettlement,
    ancestry: &OriginalContinuity,
    control_names: &AbsentReadNames,
    access: DirectoryAccess,
    visit: &mut dyn FnMut(&dyn HeldApplicantSelection) -> Result<(), Unavailable>,
) -> Result<(), Unconfirmed> {
    struct FirstSelection<'a> {
        first: VerifiedFirstActive<'a>,
        assessment_root: Option<&'a File>,
        report_context: Option<WritingContext<'a>>,
        exclusion_context: Option<WritingContext<'a>>,
        draft_context: Option<WritingContext<'a>>,
        priorities_context: Option<WritingContext<'a>>,
        #[cfg(feature = "protected-employer-discovery")]
        employer_history_context: Option<WritingContext<'a>>,
        #[cfg(feature = "protected-employer-discovery")]
        discovery_context: Option<WritingContext<'a>>,
        #[cfg(feature = "protected-employer-discovery")]
        application_context: Option<WritingContext<'a>>,
        #[cfg(feature = "protected-employer-discovery")]
        publication_context: Option<WritingContext<'a>>,
        company_review: bool,
    }
    #[cfg(feature = "protected-employer-discovery")]
    impl FirstSelection<'_> {
        fn lend_company_policy(
            &self,
            context: Option<WritingContext<'_>>,
            visit: &mut crate::saved_goal_entries::DiscoveryOwnerVisit<'_>,
        ) -> Result<(), Unavailable> {
            let context = context.ok_or(Unavailable)?;
            let company = self.first.company_root.as_ref().ok_or(Unavailable)?;
            let binding = self.first.company_owner.as_ref().ok_or(Unavailable)?;
            lend_writing_owner(&self.first, context, WritingAccess::Read, |owner| {
                visit(owner, company, binding).map_err(|_| Unconfirmed)
            })
            .map_err(|_| Unavailable)
        }
    }
    impl HeldApplicantSelection for FirstSelection<'_> {
        fn original_profile(&self) -> &File {
            self.first.profile
        }
        fn pending_continuity(&self) -> Option<Arc<dyn ApplicantContinuity>> {
            Some(self.first.continuity.clone())
        }
        fn selection(&self) -> Result<ApplicantSelection, Unavailable> {
            (self.first.current)()
                .then(|| self.first.selected())
                .ok_or(Unavailable)
        }
        fn selection_between_route_checks(&self) -> Result<ApplicantSelection, Unavailable> {
            Ok(self.first.selected())
        }
        fn assessment_writing_root(&self) -> Option<&File> {
            self.assessment_root
        }
        fn company_writing_root(&self) -> Option<&CompanyWritingRoot<'_>> {
            self.first.company_root.as_ref()
        }
        fn company_review_owner(&self) -> Option<&super::super::company_consent::OwnerBinding> {
            self.first
                .company_owner
                .as_ref()
                .filter(|_| self.company_review)
        }
        fn with_report_owner(
            &self,
            access: WritingAccess,
            visit: &mut dyn FnMut(&HeldWritingOwner<'_>) -> Result<(), Unavailable>,
        ) -> Result<(), Unavailable> {
            let context = self.report_context.ok_or(Unavailable)?;
            lend_writing_owner(&self.first, context, access, |owner| {
                visit(owner).map_err(|_| Unconfirmed)
            })
            .map_err(|_| Unavailable)
        }
        fn with_open_application_owner(
            &self,
            access: WritingAccess,
            visit: &mut dyn FnMut(&HeldWritingOwner<'_>) -> Result<(), Unavailable>,
        ) -> Result<(), Unavailable> {
            let context = self.draft_context.ok_or(Unavailable)?;
            lend_writing_owner(&self.first, context, access, |owner| {
                visit(owner).map_err(|_| Unconfirmed)
            })
            .map_err(|_| Unavailable)
        }
        fn with_company_priorities_owner(
            &self,
            access: WritingAccess,
            visit: &mut dyn FnMut(&HeldCompanyPrioritiesOwner<'_>) -> Result<(), Unavailable>,
        ) -> Result<(), Unavailable> {
            let context = self.priorities_context.ok_or(Unavailable)?;
            lend_writing_owner(&self.first, context, access, |owner| {
                visit(&HeldCompanyPrioritiesOwner(owner)).map_err(|_| Unconfirmed)
            })
            .map_err(|_| Unavailable)
        }
        fn with_exclusion_owner(
            &self,
            access: WritingAccess,
            visit: &mut dyn FnMut(&HeldWritingOwner<'_>) -> Result<(), Unavailable>,
        ) -> Result<(), Unavailable> {
            let context = self.exclusion_context.ok_or(Unavailable)?;
            lend_writing_owner(&self.first, context, access, |owner| {
                visit(owner).map_err(|_| Unconfirmed)
            })
            .map_err(|_| Unavailable)
        }
        #[cfg(feature = "protected-employer-discovery")]
        fn with_employer_application_history(
            &self,
            visit: &mut crate::saved_goal_entries::DiscoveryOwnerVisit<'_>,
        ) -> Result<(), Unavailable> {
            self.lend_company_policy(self.employer_history_context, visit)
        }
        #[cfg(feature = "protected-employer-discovery")]
        fn with_discovery_owner(
            &self,
            visit: &mut crate::saved_goal_entries::DiscoveryOwnerVisit<'_>,
        ) -> Result<(), Unavailable> {
            self.lend_company_policy(self.discovery_context, visit)
        }
        #[cfg(feature = "protected-employer-discovery")]
        fn with_campaign_application_owner(
            &self,
            visit: &mut crate::saved_goal_entries::DiscoveryOwnerVisit<'_>,
        ) -> Result<(), Unavailable> {
            self.lend_company_policy(self.application_context, visit)
        }
        #[cfg(feature = "protected-employer-discovery")]
        fn with_assessment_writer(
            &self,
            visit: &mut crate::saved_goal_entries::AssessmentPublicationVisit<'_>,
        ) -> Result<(), Unavailable> {
            let context = self.publication_context.ok_or(Unavailable)?;
            lend_writing_owner(&self.first, context, WritingAccess::Write, |owner| {
                visit(AssessmentWritingOwner(owner), self.first.deferred_discovery)
                    .map_err(|_| Unconfirmed)
            })
            .map_err(|_| Unavailable)
        }
    }
    with_verified_first_active(
        outer,
        settlement,
        ancestry,
        control_names,
        access,
        |first| {
            let personal_directory = access == DirectoryAccess::PersonalDecision;
            #[cfg(feature = "protected-employer-discovery")]
            let personal_directory =
                personal_directory || access == DirectoryAccess::PersonalPublication;
            let held = FirstSelection {
                assessment_root: personal_directory.then_some(first.root),
                report_context: (access == DirectoryAccess::PersonalReport)
                    .then(|| WritingContext::new(outer, settlement)),
                draft_context: (access == DirectoryAccess::OpenApplication)
                    .then(|| WritingContext::new(outer, settlement)),
                priorities_context: (access == DirectoryAccess::CompanyPriorities)
                    .then(|| WritingContext::new(outer, settlement)),
                exclusion_context: matches!(
                    access,
                    DirectoryAccess::SavedEmployerDecision
                        | DirectoryAccess::EmployerDecisionHistory
                )
                .then(|| WritingContext::new(outer, settlement)),
                #[cfg(feature = "protected-employer-discovery")]
                employer_history_context: (access == DirectoryAccess::EmployerApplicationHistory)
                    .then(|| WritingContext::new(outer, settlement)),
                #[cfg(feature = "protected-employer-discovery")]
                discovery_context: (access == DirectoryAccess::EmployerDiscovery)
                    .then(|| WritingContext::new(outer, settlement)),
                #[cfg(feature = "protected-employer-discovery")]
                application_context: (access == DirectoryAccess::CampaignApplication)
                    .then(|| WritingContext::new(outer, settlement)),
                #[cfg(feature = "protected-employer-discovery")]
                publication_context: (access == DirectoryAccess::PersonalPublication)
                    .then(|| WritingContext::new(outer, settlement)),
                company_review: matches!(
                    access,
                    DirectoryAccess::CompanyReview | DirectoryAccess::CompanyFollowCheck
                ),
                first,
            };
            visit(&held).map_err(|_| Unconfirmed)
        },
    )
}

#[derive(Clone, Copy)]
pub(crate) enum WritingAccess {
    Read,
    Write,
}

/// Deny-only witness retained between protected computation and release. Its
/// independent observations carry no directory lock, account fence or reusable grant.
pub(crate) struct PendingWritingOwner {
    receipt: EnrollmentReceipt,
    root_original: ObjectWitness,
    settlement: ObjectWitness,
    continuity: Arc<dyn ApplicantContinuity>,
}

impl PendingWritingOwner {
    // This can only retire a remembered witness. A negative result still
    // requires every fresh owner and custody check before any access.
    pub(crate) fn continuity_lost(&self) -> bool {
        !self.continuity.current()
    }

    pub(crate) fn matches(&self, held: &HeldWritingOwner<'_>) -> bool {
        self.continuity.current()
            && &self.receipt == held.receipt
            && &self.root_original == held.original
            && &self.settlement == held.settlement
            && held.current()
            && self.continuity.current()
    }
}

/// The exact personal writing directory is lent only with a fresh current
/// original and the requested directory lock. No goal or saved-goal authority
/// is needed. A store operation can rejoin this custody at each effect cut.
pub(crate) struct HeldWritingOwner<'a> {
    pub(super) profile: &'a File,
    pub(crate) directory: &'a File,
    pub(crate) receipt: &'a EnrollmentReceipt,
    pub(super) applicant_label: &'a str,
    workspace_code: &'a str,
    pub(crate) original: &'a ObjectWitness,
    pub(super) access: WritingAccess,
    pub(super) principal: u32,
    pub(super) workspace: &'a File,
    pub(super) workspace_location: PathBuf,
    pub(super) writing_name: String,
    pub(super) workspace_original: &'a ObjectWitness,
    pub(super) control_parent: &'a File,
    pub(super) control_original: &'a ObjectWitness,
    pub(super) settlement: &'a ObjectWitness,
    current: &'a dyn Fn() -> bool,
    route: &'a dyn Fn() -> bool,
    continuity: Arc<dyn ApplicantContinuity>,
}

/// Existing company-priority custody. Other writing purposes cannot issue it
/// or recover the general-purpose owner from it.
pub(crate) struct HeldCompanyPrioritiesOwner<'a>(&'a HeldWritingOwner<'a>);

impl HeldCompanyPrioritiesOwner<'_> {
    pub(crate) fn current(&self) -> bool {
        self.0.current()
    }

    pub(crate) fn discovery_current(&self) -> bool {
        self.0.discovery_current()
    }

    pub(crate) fn matches(
        &self,
        root: &CompanyWritingRoot<'_>,
        applicant: Uuid,
        enrollment: Uuid,
        selection: Uuid,
    ) -> bool {
        self.same_root(root)
            && self.0.receipt.applicant_id == applicant
            && self.0.receipt.enrollment_generation == enrollment
            && self.0.receipt.selection_generation == selection
            && self.current()
    }

    fn same_root(&self, root: &CompanyWritingRoot<'_>) -> bool {
        self.0.original == root.original
            && self.0.workspace_location.join(&self.0.writing_name) == root.location
            && root.original.rejoin(root.directory, true).is_ok()
            && root.review_continuity.current()
    }
}

/// Only the verified opening's publication lender can seal this writing loan.
#[cfg(feature = "protected-employer-discovery")]
pub(crate) struct AssessmentWritingOwner<'a>(&'a HeldWritingOwner<'a>);

#[cfg(feature = "protected-employer-discovery")]
impl<'a> AssessmentWritingOwner<'a> {
    pub(crate) fn original(&self) -> &'a HeldWritingOwner<'a> {
        self.0
    }
}

impl HeldWritingOwner<'_> {
    /// Names for review only. Neither display value can resolve an account.
    pub(crate) fn review_labels(&self) -> Result<(&str, &str), Unavailable> {
        self.current()
            .then_some((self.workspace_code, self.applicant_label))
            .ok_or(Unavailable)
    }

    /// Bind one active document view to the already held profile, never to
    /// the naming path alone. This is not a reusable grant.
    pub(crate) fn profile_identity(&self) -> Option<(u64, u64)> {
        use std::os::unix::fs::MetadataExt;
        if !self.current() {
            return None;
        }
        let metadata = self.profile.metadata().ok()?;
        self.current().then_some((metadata.dev(), metadata.ino()))
    }

    pub(crate) fn current(&self) -> bool {
        (self.current)() && self.own_facts_current() && (self.current)()
    }

    /// The directories and the person of this loan, without the route which
    /// issued it. Only a guard which verifies the route itself may use this.
    pub(crate) fn own_facts_current(&self) -> bool {
        self.original.rejoin(self.directory, true).is_ok()
            && self.workspace_original.rejoin(self.workspace, true).is_ok()
            && self
                .control_original
                .rejoin(self.control_parent, true)
                .is_ok()
            && self.principal == unsafe { libc::geteuid() }
    }

    /// Answer one file operation of a private store. Verify the complete
    /// route once, then every fact in `own`, then the complete route once
    /// more. `still` compares the store's watches last, so an object which
    /// changes after its own check is refused in the same answer.
    pub(super) fn verify_around(
        &self,
        own: impl FnOnce() -> bool,
        still: impl FnOnce() -> bool,
    ) -> bool {
        if !(self.route)() {
            return false;
        }
        #[cfg(test)]
        route_checks::reach(route_checks::Between::RouteAndOwnFacts);
        if !own() {
            return false;
        }
        #[cfg(test)]
        route_checks::reach(route_checks::Between::OwnFactsAndRoute);
        (self.route)() && self.continuity.current() && still()
    }

    /// Recheck the already held objects without rejoining their directories or pager.
    pub(crate) fn discovery_current(&self) -> bool {
        self.continuity.current()
            && self.original.rejoin(self.directory, true).is_ok()
            && self.principal == unsafe { libc::geteuid() }
            && self.continuity.current()
    }

    pub(crate) fn discovery_reader(&self) -> Self {
        Self {
            profile: self.profile,
            directory: self.directory,
            receipt: self.receipt,
            applicant_label: self.applicant_label,
            workspace_code: self.workspace_code,
            original: self.original,
            access: WritingAccess::Read,
            principal: self.principal,
            workspace: self.workspace,
            workspace_location: self.workspace_location.clone(),
            writing_name: self.writing_name.clone(),
            workspace_original: self.workspace_original,
            control_parent: self.control_parent,
            control_original: self.control_original,
            settlement: self.settlement,
            current: self.current,
            route: self.route,
            continuity: self.continuity.clone(),
        }
    }

    pub(crate) fn pending_owner(&self) -> PendingWritingOwner {
        PendingWritingOwner {
            receipt: self.receipt.clone(),
            root_original: self.original.clone(),
            settlement: self.settlement.clone(),
            continuity: self.continuity.clone(),
        }
    }
}

#[derive(Clone, Copy)]
struct WritingContext<'a> {
    principal: u32,
    control_parent: &'a File,
    control_original: &'a ObjectWitness,
    settlement: &'a ObjectWitness,
}

impl<'a> WritingContext<'a> {
    fn new(outer: &'a HeldControl<'_>, settlement: &'a settlement::HeldSettlement) -> Self {
        Self {
            principal: outer.original.origin.principal,
            control_parent: outer.path.last(),
            control_original: &outer.original.origin.control_parent,
            settlement: settlement.identity(),
        }
    }
}

/// The registry and selected applicant are already held. Lend the separate
/// nonblocking writing lock without reentering the enrollment/goal route.
fn lend_writing_owner<T>(
    first: &VerifiedFirstActive<'_>,
    context: WritingContext<'_>,
    access: WritingAccess,
    visit: impl FnOnce(&HeldWritingOwner<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    let directory = open_child(first.root, c".", DIRECTORY)?;
    let mode = match access {
        WritingAccess::Read => libc::LOCK_SH,
        WritingAccess::Write => libc::LOCK_EX,
    };
    crate::applicant_enrollment_bootstrap::linux::lock_without_waiting(&directory, mode)?;
    let held = HeldWritingOwner {
        profile: first.profile,
        directory: &directory,
        receipt: &first.receipt,
        applicant_label: &first.applicant_label,
        workspace_code: &first.workspace_code,
        original: first.root_original,
        access,
        principal: context.principal,
        workspace: first.workspace,
        workspace_location: first.workspace_location.clone(),
        writing_name: first.root_name.clone(),
        workspace_original: first.workspace_original,
        control_parent: context.control_parent,
        control_original: context.control_original,
        settlement: context.settlement,
        current: first.current,
        route: first.route,
        continuity: first.continuity.clone(),
    };
    if !held.current() {
        return Err(Unconfirmed);
    }
    let outcome = visit(&held);
    if !held.current() {
        return Err(Unconfirmed);
    }
    outcome
}

pub(super) fn with_protected_writing<T>(
    outer: &HeldControl<'_>,
    settlement: &settlement::HeldSettlement,
    ancestry: &OriginalContinuity,
    control_names: &AbsentReadNames,
    access: WritingAccess,
    visit: impl FnOnce(&HeldWritingOwner<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    with_verified_first_active(
        outer,
        settlement,
        ancestry,
        control_names,
        DirectoryAccess::None,
        |first| {
            lend_writing_owner(
                &first,
                WritingContext::new(outer, settlement),
                access,
                visit,
            )
        },
    )
}

/// The digest of the whole log: the enrollment's records and, once a company
/// was followed, its entries, which grow with every abandoned attempt.
fn preparation_digest(log: &File) -> Result<[u8; 32], Unconfirmed> {
    let limit = MAX_CONTROL_BYTES + 65_536;
    let mut original = log.try_clone()?;
    original.rewind()?;
    let mut bytes = Vec::new();
    original.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(Unconfirmed);
    }
    Ok(Sha256::digest(bytes).into())
}

fn committed<T>(result: PreparedPairResult<T>) -> Result<T, Unconfirmed> {
    match result {
        PreparedPairResult::CommittedCandidate(value) => Ok(value),
        _ => Err(Unconfirmed),
    }
}

struct PreparedRegistryWrite<'a, 'control> {
    workspace: &'a AllocatedWorkspace<'control>,
    control_log: &'a File,
    records: [Record; 8],
    control_observation: OriginalContinuity,
    main: File,
    journal: File,
    read_journal: File,
    main_original: ObjectWitness,
    journal_original: ObjectWitness,
    content: &'a PreparedRegistryContent,
}

impl<'a, 'control> PreparedRegistryWrite<'a, 'control> {
    fn admit(
        workspace: &'a AllocatedWorkspace<'control>,
        control_log: &'a mut File,
        pair: FreshRegistryLeaves,
        content: &'a PreparedRegistryContent,
    ) -> Result<Self, Unconfirmed> {
        let control_observation = OriginalContinuity::new()?;
        control_observation.observe_changes(control_log, libc::IN_MODIFY)?;
        let FreshRegistryLeaves {
            main,
            journal,
            records,
        } = pair;
        let metadata_main = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH)
            .open(descriptor_path(&main.file))?;
        let read_journal = File::open(descriptor_path(&journal.file))?;
        if ObjectWitness::original(&metadata_main, false)? != main.original
            || ObjectWitness::original(&read_journal, false)? != journal.original
        {
            return Err(Unconfirmed);
        }
        // Closing another ordinary fd for the main can drop SQLite's process
        // locks. Retain only its metadata descriptor before opening the pager.
        let main_original = main.original.clone();
        drop(main);
        let held = Self {
            workspace,
            control_log,
            records,
            control_observation,
            main: metadata_main,
            journal: journal.file,
            read_journal,
            main_original,
            journal_original: journal.original,
            content,
        };
        held.current().then_some(held).ok_or(Unconfirmed)
    }

    fn pair(&self) -> Result<OriginalRegistryPair<'_>, Unconfirmed> {
        let parent = self
            .workspace
            .control
            .data_parent
            .as_ref()
            .ok_or(Unconfirmed)?;
        Ok(OriginalRegistryPair {
            control: &self.workspace.origin,
            parent_path: &parent.location,
            parent: parent.original_directory(),
            workspace_name: self.workspace.name.to_str().map_err(|_| Unconfirmed)?,
            workspace: &self.workspace.child,
            main: &self.main,
            journal: &self.journal,
            recorded: RecordedPair {
                parent: &self.workspace.control.original.origin.workspace,
                main: &self.main_original,
                journal: &self.journal_original,
            },
        })
    }

    fn preparation_digest(&self) -> Result<[u8; 32], Unconfirmed> {
        let digest = preparation_digest(self.control_log)?;
        self.current().then_some(digest).ok_or(Unconfirmed)
    }

    fn current(&self) -> bool {
        let outer = self.workspace.control;
        let verify_control = || -> Result<bool, Unconfirmed> {
            let (current, publication, _) = recover(&outer.path, outer.review.as_ref())?;
            let mut original_log = self.control_log.try_clone()?;
            original_log.rewind()?;
            Ok(publication == outer.original
                && same_object(&current, &original_log)?
                && history(&mut original_log)? == self.records)
        };
        self.control_observation.current()
            && self.workspace.can_release()
            && verify_control().unwrap_or(false)
            && self
                .workspace
                .registry_record_offset(&self.records)
                .is_ok_and(|at| {
                    matches!(
                        compare_originals(&self.workspace.objects(), &self.records[at..]),
                        Ok(PreparationStatus::OriginalPairCreated)
                    )
                })
            && [
                c"applicant-registry.sqlite3-wal",
                c"applicant-registry.sqlite3-shm",
            ]
            .into_iter()
            .all(|sidecar| {
                observed_leaf(&self.workspace.child, sidecar).is_ok_and(|found| found.is_none())
            })
            && self.control_observation.current()
            && self.workspace.can_release()
    }
}

impl PreparedPairCustody for PreparedRegistryWrite<'_, '_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        #[cfg(test)]
        super::super::binding_fault::observe(at);
        self.current()
            && (at != PreparedPairUse::BeforeClose
                || self.content.finish_pager_write(&self.main, &self.journal))
            && self.current()
    }

    fn admit_content_writes(&self) -> bool {
        self.current() && self.content.begin_pager_write() && self.current()
    }
}

/// The current account-control owner retains the exact prepared files and its
/// live Review independently from the registry bytes. This path is read-only.
#[cfg(test)]
pub(super) fn read_initialized_registry(outer: &HeldControl<'_>) -> Result<bool, Unconfirmed> {
    let original = PreparedRegistryRead::admit(outer)?;
    original
        .pair()?
        .read_initialized_empty(&original)
        .map_err(|_| Unconfirmed)
}

/// Source checks need exclusive custody, but may never extend the registry.
#[derive(Clone, Copy)]
enum RegistryAccess {
    Passive,
    ExistingCompany,
    FollowCompany,
}

struct PreparedRegistryRead<'a> {
    allocated: AllocatedWorkspace<'a>,
    control_log: File,
    main: File,
    journal: File,
    main_original: ObjectWitness,
    journal_original: ObjectWitness,
    preparation: ExistingPreparation,
    extension_settlement: Option<settlement::HeldSettlement>,
    consent: Box<dyn PassiveRegistryConsent + 'a>,
    continuity: OriginalContinuity,
    registry_names: AbsentReadNames,
    writable: Option<WritableRegistry>,
}

struct WritableRegistry {
    journal: File,
    database: PreparedRegistryContent,
    control_contents: OriginalContinuity,
}

impl<'a> PreparedRegistryRead<'a> {
    fn admit(outer: &'a HeldControl<'a>) -> Result<Self, Unconfirmed> {
        Self::admit_original(outer, RegistryAccess::Passive)
    }

    fn admit_original(
        outer: &'a HeldControl<'a>,
        access: RegistryAccess,
    ) -> Result<Self, Unconfirmed> {
        let writable = matches!(access, RegistryAccess::FollowCompany);
        if outer.original.version != 2 || !outer.still_current() {
            return Err(Unconfirmed);
        }
        let consent = outer.review.hold_passive_registry().ok_or(Unconfirmed)?;
        let mut control_log = OpenOptions::new()
            .read(true)
            .append(writable)
            .open(descriptor_path(&outer.control))?;
        let lock = match access {
            RegistryAccess::Passive => libc::LOCK_SH,
            RegistryAccess::ExistingCompany | RegistryAccess::FollowCompany => libc::LOCK_EX,
        };
        crate::applicant_enrollment_bootstrap::linux::lock_without_waiting(&control_log, lock)?;
        outer.original.origin.control.rejoin(&control_log, false)?;
        let continuity = OriginalContinuity::new()?;
        continuity.observe(&control_log, !writable)?;
        let existing = read_existing_preparation(&mut control_log)?;
        let records = &existing.records;
        let [
            Record::WorkspaceReserved {
                version: 1,
                parent_origin,
                reviewed,
                child: reserved_id,
            },
            Record::CreatingWorkspace,
            Record::WorkspaceDurable {
                original: workspace,
            },
            Record::Reserved {
                version: 1,
                origin,
                reviewed: preparation,
            },
            Record::CreatingRegistry,
            Record::RegistryDurable { original: main_id },
            Record::CreatingJournal,
            Record::JournalDurable {
                original: journal_id,
            },
        ] = records.as_slice()
        else {
            return Err(Unconfirmed);
        };
        let expected_origin = ControlOrigin {
            workspace: workspace.clone(),
            ..outer.original.origin.clone()
        };
        if parent_origin != &outer.original.origin
            || reviewed != outer.review.reviewed()
            || Some(*reserved_id) != outer.original.child_reservation
            || origin != &expected_origin
            || preparation != reviewed
        {
            return Err(Unconfirmed);
        }
        let name = reserved_name(&outer.original)?;
        let child = held_child(outer.review.workspace(), &name)?.ok_or(Unconfirmed)?;
        continuity.observe(&child, false)?;
        let registry_names = AbsentReadNames::observe(&child, REGISTRY_SIDECARS)?;
        let main = open_child(&child, REGISTRY, libc::O_PATH)?;
        let journal_pin = open_child(&child, JOURNAL, libc::O_PATH)?;
        continuity.observe(&main, !writable)?;
        continuity.observe(&journal_pin, !writable)?;
        main_id.rejoin(&main, false)?;
        journal_id.rejoin(&journal_pin, false)?;
        let journal = File::open(descriptor_path(&journal_pin))?;
        journal_id.rejoin(&journal, false)?;
        let writable = if writable {
            let write_journal = OpenOptions::new()
                .read(true)
                .write(true)
                .open(descriptor_path(&journal_pin))?;
            journal_id.rejoin(&write_journal, false)?;
            let database = PreparedRegistryContent::new()?;
            database.watch(&main)?;
            database.watch(&journal)?;
            let control_contents = OriginalContinuity::new()?;
            control_contents.observe(&control_log, true)?;
            Some(WritableRegistry {
                journal: write_journal,
                database,
                control_contents,
            })
        } else {
            None
        };
        let (main_original, journal_original) = (main_id.clone(), journal_id.clone());
        let mut held = Self {
            allocated: AllocatedWorkspace {
                control: outer,
                child,
                name,
                origin: expected_origin,
            },
            control_log,
            main,
            journal,
            main_original,
            journal_original,
            preparation: existing,
            extension_settlement: None,
            consent,
            continuity,
            registry_names,
            writable,
        };
        if let Some(lifecycle) = held.preparation.lifecycle.as_ref() {
            let published = open_child(
                outer.path.last(),
                ORIGINAL,
                libc::O_RDONLY | libc::O_NONBLOCK,
            )?;
            let (_, publication, bytes) = read_published_control(&outer.path, &published)?;
            let original_digest: [u8; 32] = Sha256::digest(&bytes).into();
            if publication != outer.original {
                return Err(Unconfirmed);
            }
            let independent =
                settlement::HeldSettlement::open(outer.path.last(), &original_digest)?;
            let (_, settlement_digest) = independent.company_original_digests();
            if independent.evidence().preparation_digest != held.preparation.prefix_digest
                || !lifecycle.matches_original_seed(
                    held.preparation.prefix_digest,
                    settlement_digest,
                    held.pair()?.identity()?,
                )
            {
                return Err(Unconfirmed);
            }
            held.extension_settlement = Some(independent);
        }
        if !held.current() {
            return Err(Unconfirmed);
        }
        Ok(held)
    }

    fn pair(&self) -> Result<super::super::registry::OriginalRegistryPair<'_>, Unconfirmed> {
        let parent = self
            .allocated
            .control
            .data_parent
            .as_ref()
            .ok_or(Unconfirmed)?;
        let workspace_name = self.allocated.name.to_str().map_err(|_| Unconfirmed)?;
        Ok(super::super::registry::OriginalRegistryPair {
            recorded: RecordedPair {
                parent: &self.allocated.control.original.origin.workspace,
                main: &self.main_original,
                journal: &self.journal_original,
            },
            control: &self.allocated.origin,
            parent_path: &parent.location,
            parent: parent.original_directory(),
            workspace_name,
            workspace: &self.allocated.child,
            main: &self.main,
            journal: &self.journal,
        })
    }

    fn current(&self) -> bool {
        #[cfg(test)]
        route_checks::count();
        let outer = self.allocated.control;
        let control_matches = || -> Result<bool, Unconfirmed> {
            let current = outer.rejoin_publication()?;
            Ok(same_object(&current, &self.control_log)?
                && matches_original_bytes(&self.control_log, &self.preparation.complete_bytes))
        };
        self.consent.original_review_current()
            && self
                .writable
                .as_ref()
                .is_none_or(|write| write.database.current() && write.control_contents.current())
            && self
                .extension_settlement
                .as_ref()
                .is_none_or(|settlement| settlement.current(outer.path.last()))
            && self.continuity.current()
            && self.allocated.still_current()
            && control_matches().unwrap_or(false)
            && matches!(
                compare_originals(&self.allocated.objects(), &self.preparation.records[3..]),
                Ok(PreparationStatus::OriginalPairCreated)
            )
            && self.registry_names.current()
            && self.continuity.current()
    }
}

impl private_sqlite::PreparedPairCustody for PreparedRegistryRead<'_> {
    fn originals_current(&self, _: private_sqlite::PreparedPairUse) -> bool {
        self.current()
    }
}

#[cfg(test)]
mod company_priorities_access_tests {
    use super::DirectoryAccess;

    #[test]
    fn a_priority_visit_holds_existing_company_custody_without_entering_the_exclusion_lane() {
        let access = DirectoryAccess::CompanyPriorities;
        assert!(access.exclusive_company());
        assert!(access.reads_company());
        assert!(!access.exclusion());
        assert!(access != DirectoryAccess::OpenApplication);
        assert!(access != DirectoryAccess::PersonalReport);
        assert!(access != DirectoryAccess::CompanyReview);
    }
}
