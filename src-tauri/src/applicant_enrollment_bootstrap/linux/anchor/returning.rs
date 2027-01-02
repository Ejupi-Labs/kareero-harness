//! Existing-only return to a named enrollment with independent settlement.
use super::{settlement::HeldSettlement, *};
use crate::applicant_enrollment_review::ApplicantReviewPresentation;
use crate::recorded_object::RecordedObject;

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct ReturningSnapshot {
    pub(crate) presentation: ApplicantReviewPresentation,
    pub(crate) original: EnrollmentReceipt,
    pub(crate) active: EnrollmentReceipt,
    settlement: ObjectWitness,
}

impl ReturningSnapshot {
    pub(super) fn new(
        presentation: ApplicantReviewPresentation,
        original: EnrollmentReceipt,
        active: EnrollmentReceipt,
        settlement: ObjectWitness,
    ) -> Self {
        Self {
            presentation,
            original,
            active,
            settlement,
        }
    }
}

struct ReturnCustody<'a> {
    workspace: &'a ReviewWorkspace,
    origin: &'a PublishedControl,
    settlement: &'a HeldSettlement,
    parent: File,
    ancestry: OriginalContinuity,
    control_names: &'a AbsentReadNames,
}

impl PassiveRegistryConsent for &ReturnCustody<'_> {
    fn original_review_current(&self) -> bool {
        self.workspace.original_route_is_current()
            && self.ancestry.current()
            && self.settlement.current(&self.parent)
            && self.control_names.current()
    }
}

impl HeldApplicantReview for ReturnCustody<'_> {
    fn owner(&self) -> [u8; 16] {
        self.origin.origin.owner
    }
    fn reviewed(&self) -> &ReviewedPreparation {
        &self.origin.reviewed
    }
    fn current(&self) -> &ApplicantContext {
        &self.reviewed().expected
    }
    fn recovery_context(&self) -> [u8; 16] {
        self.origin.recovery_context
    }
    fn workspace(&self) -> &File {
        self.workspace.original_directory()
    }
    fn workspace_witness(&self) -> &ObjectWitness {
        self.workspace.original_identity()
    }
    fn take_initialization_grant(&self) -> bool {
        false
    }
    fn hold_control_publication(&self) -> Option<Box<dyn ProvisionalEffectCustody + '_>> {
        None
    }
    fn expects_allocated_registry(&self) -> bool {
        true
    }
    fn hold_passive_registry(&self) -> Option<Box<dyn PassiveRegistryConsent + '_>> {
        (&self)
            .original_review_current()
            .then(|| Box::new(self) as _)
    }
}

pub(crate) fn read_returning<T>(
    config: &Path,
    workspace: &Path,
    project: impl FnOnce(ReturningSnapshot) -> T,
) -> Result<T, Unconfirmed> {
    with_returning_control(
        config,
        workspace,
        |original, settlement, _, control_names| {
            allocation::read_returning(original, settlement, control_names, project)
        },
    )
}

/// Shared existing-only account custody. The visitor runs before either the
/// account fence or the verified physical route can be released.
fn with_returning_control<T>(
    config: &Path,
    workspace: &Path,
    visit: impl FnOnce(
        &HeldControl<'_>,
        &HeldSettlement,
        &OriginalContinuity,
        &AbsentReadNames,
    ) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    with_account_control(config, workspace, libc::LOCK_SH, visit)
}

pub(super) fn with_account_control<T>(
    config: &Path,
    workspace: &Path,
    account_lock: i32,
    visit: impl FnOnce(
        &HeldControl<'_>,
        &HeldSettlement,
        &OriginalContinuity,
        &AbsentReadNames,
    ) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    let data_parent = ReviewWorkspace::open(workspace)?;
    let (mut path, components) = account_config_path(config)?;
    for name in components {
        let next = open_child(path.last(), &name, DIRECTORY)?;
        require_owner_only(&next, true)?;
        path.push(name, next);
    }
    // The original or any qualified writer using this account route excludes
    // the reader while changing the control, pair or selection.
    crate::applicant_enrollment_bootstrap::linux::lock_without_waiting(path.last(), account_lock)?;
    let directory = open_child(path.last(), CONTROL_DIRECTORY, DIRECTORY)?;
    require_owner_only(&directory, true)?;
    path.push(CONTROL_DIRECTORY.to_owned(), directory);
    path.recheck()?;

    let ancestry = OriginalContinuity::new()?;
    for ancestor in &path.directories {
        ancestry.observe(ancestor, false)?;
    }
    let receipt_file = open_child(path.last(), ORIGINAL, libc::O_RDONLY | libc::O_NONBLOCK)?;
    ancestry.observe(&receipt_file, true)?;
    let control_names = AbsentReadNames::observe(path.last(), &[PENDING, settlement::STAGED])?;
    let (control, origin, publication_bytes) = read_published_control(&path, &receipt_file)?;
    let digest: [u8; 32] = Sha256::digest(&publication_bytes).into();
    let settlement = HeldSettlement::open(path.last(), &digest)?;
    let evidence = settlement.evidence();
    if origin.version != 2
        || !origin
            .origin
            .workspace
            .is_same_object(data_parent.original_identity())
        || evidence.receipt.operation_id.as_bytes() != &origin.reviewed.operation
        || evidence.receipt.applicant_id.as_bytes() != &origin.reviewed.applicant
    {
        return Err(Unconfirmed);
    }
    let scope = ReturnCustody {
        workspace: &data_parent,
        origin: &origin,
        settlement: &settlement,
        parent: path.last().try_clone()?,
        ancestry: ancestry.clone(),
        control_names: &control_names,
    };
    check_scope(
        &scope,
        origin.reviewed.operation,
        origin.recovery_context,
        Action::Check,
    )?;
    let original = HeldControl {
        data_parent: Some(ReviewWorkspace::open(workspace)?),
        fresh: false,
        path,
        control,
        original: origin.clone(),
        publication_bytes,
        review: Box::new(scope),
        context: origin.recovery_context,
    };
    visit(&original, &settlement, &ancestry, &control_names)
}

/// Goal-independent use under the original existing-only account custody.
/// The separate writing-directory lock lives only for this native callback.
pub(crate) fn with_protected_writing<T>(
    config: &Path,
    workspace: &Path,
    access: allocation::WritingAccess,
    visit: impl FnOnce(&allocation::HeldWritingOwner<'_>) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    #[cfg(test)]
    applicant_checks::count();
    with_returning_control(
        config,
        workspace,
        |original, settlement, ancestry, control_names| {
            allocation::with_protected_writing(
                original,
                settlement,
                ancestry,
                control_names,
                access,
                visit,
            )
        },
    )
}

/// The stock main-window issuer admits named opening purposes for the first
/// settled applicant. It accepts no identity or durable grant from the renderer.
pub(crate) struct FirstApplicantAuthority {
    config: PathBuf,
}

impl FirstApplicantAuthority {
    pub(crate) fn new(config: PathBuf) -> Self {
        Self { config }
    }
}

impl crate::saved_goal_entries::ApplicantAuthority for FirstApplicantAuthority {
    fn permits(&self, purpose: crate::saved_goal_entries::ApplicantPurpose) -> bool {
        use crate::saved_goal_entries::{ApplicantPurpose, SavedGoalFeature};
        #[cfg(feature = "protected-employer-discovery")]
        if matches!(
            purpose,
            ApplicantPurpose::EmployerDiscovery
                | ApplicantPurpose::EmployerApplicationHistory
                | ApplicantPurpose::OpeningRetire
                | ApplicantPurpose::CampaignApplication
        ) {
            return true;
        }
        matches!(
            purpose,
            ApplicantPurpose::Capture
                | ApplicantPurpose::Feature(SavedGoalFeature::VerifiedOpenings)
                | ApplicantPurpose::Feature(SavedGoalFeature::FollowedCompanies)
                | ApplicantPurpose::CompanyShelf
                | ApplicantPurpose::CompanyReview
                | ApplicantPurpose::CompanyFollowCheck
                | ApplicantPurpose::OpenApplication
                | ApplicantPurpose::CompanyPriorities
                | ApplicantPurpose::SavedEmployerDecision
                | ApplicantPurpose::EmployerDecisionHistory
                | ApplicantPurpose::OpeningFacts
                | ApplicantPurpose::OpeningReview
                | ApplicantPurpose::OpeningCommit
                | ApplicantPurpose::OpeningHistory
                | ApplicantPurpose::PriorApplicationHistory
        )
    }

    fn retire_on_loss(&self) -> bool {
        true
    }

    fn with_hold(
        &self,
        profile: &Path,
        goal: Uuid,
        visit: &mut dyn FnMut(
            &dyn crate::saved_goal_entries::HeldApplicantSelection,
        ) -> Result<(), crate::saved_goal_entries::Unavailable>,
    ) -> Result<(), crate::saved_goal_entries::Unavailable> {
        use crate::saved_goal_entries::Unavailable;
        if goal.is_nil() {
            return Err(Unavailable);
        }
        with_returning_control(
            &self.config,
            profile,
            |original, settlement, ancestry, control_names| {
                allocation::with_first_active(
                    original,
                    settlement,
                    ancestry,
                    control_names,
                    allocation::DirectoryAccess::None,
                    visit,
                )
            },
        )
        .map_err(|_| Unavailable)
    }

    fn with_purpose_hold(
        &self,
        purpose: crate::saved_goal_entries::ApplicantPurpose,
        profile: &Path,
        goal: Uuid,
        visit: &mut dyn FnMut(
            &dyn crate::saved_goal_entries::HeldApplicantSelection,
        ) -> Result<(), crate::saved_goal_entries::Unavailable>,
    ) -> Result<(), crate::saved_goal_entries::Unavailable> {
        use crate::saved_goal_entries::{ApplicantPurpose, Unavailable};
        if !self.permits(purpose) || goal.is_nil() {
            return Err(Unavailable);
        }
        let access = match purpose {
            #[cfg(feature = "protected-employer-discovery")]
            ApplicantPurpose::OpeningCommit => allocation::DirectoryAccess::PersonalPublication,
            #[cfg(not(feature = "protected-employer-discovery"))]
            ApplicantPurpose::OpeningCommit => allocation::DirectoryAccess::PersonalDecision,
            ApplicantPurpose::OpeningHistory => allocation::DirectoryAccess::PersonalDecision,
            ApplicantPurpose::PriorApplicationHistory => {
                allocation::DirectoryAccess::PersonalReport
            }
            ApplicantPurpose::CompanyShelf => allocation::DirectoryAccess::CompanyShelf,
            ApplicantPurpose::CompanyReview => allocation::DirectoryAccess::CompanyReview,
            ApplicantPurpose::CompanyFollowCheck => allocation::DirectoryAccess::CompanyFollowCheck,
            ApplicantPurpose::OpenApplication => allocation::DirectoryAccess::OpenApplication,
            ApplicantPurpose::CompanyPriorities => allocation::DirectoryAccess::CompanyPriorities,
            ApplicantPurpose::SavedEmployerDecision => {
                allocation::DirectoryAccess::SavedEmployerDecision
            }
            ApplicantPurpose::EmployerDecisionHistory => {
                allocation::DirectoryAccess::EmployerDecisionHistory
            }
            #[cfg(feature = "protected-employer-discovery")]
            ApplicantPurpose::EmployerApplicationHistory => {
                allocation::DirectoryAccess::EmployerApplicationHistory
            }
            #[cfg(feature = "protected-employer-discovery")]
            ApplicantPurpose::EmployerDiscovery
            | ApplicantPurpose::OpeningFacts
            | ApplicantPurpose::OpeningReview => allocation::DirectoryAccess::EmployerDiscovery,
            #[cfg(feature = "protected-employer-discovery")]
            ApplicantPurpose::CampaignApplication => {
                allocation::DirectoryAccess::CampaignApplication
            }
            _ => return self.with_hold(profile, goal, visit),
        };
        let mode = if access.exclusive_company() {
            libc::LOCK_EX
        } else {
            libc::LOCK_SH
        };
        with_account_control(
            &self.config,
            profile,
            mode,
            |original, settlement, ancestry, control_names| {
                allocation::with_first_active(
                    original,
                    settlement,
                    ancestry,
                    control_names,
                    access,
                    visit,
                )
            },
        )
        .map_err(|_| Unavailable)
    }
}

/// How often this thread checked an applicant for use of the writing store.
#[cfg(test)]
pub(crate) mod applicant_checks {
    use std::cell::Cell;
    thread_local!(static COUNT: Cell<usize> = const { Cell::new(0) });
    pub(super) fn count() {
        COUNT.with(|count| count.set(count.get() + 1));
    }
    pub(crate) fn taken() -> usize {
        COUNT.with(Cell::take)
    }
}
