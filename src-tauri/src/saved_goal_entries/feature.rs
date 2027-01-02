//! Applicant-scoped child routes. The enrollment owner supplies the authority guard.
use super::{Caller, Entries, Entry, EntryInput, OriginalGoal, Route, Unavailable, handle};
use crate::goals::Goal;
use std::{cell::Cell, fs::File, path::Path, sync::Arc};
use tauri::{Manager, State, WebviewWindow};
use uuid::Uuid;

#[cfg(target_os = "linux")]
mod company_follow;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use company_follow::tests::assert_direct_company_follow;
#[cfg(target_os = "linux")]
pub(crate) use company_follow::{
    CompanyChannelPreview, CompanyReviewPreview, CompanySourcePreview, CompanyVisit,
};
#[cfg(target_os = "linux")]
mod company_records;
#[cfg(target_os = "linux")]
// Exclusion decisions and historical note access remain controlled.
#[allow(dead_code)]
mod employer_decisions;
#[cfg(target_os = "linux")]
pub(crate) use company_records::*;
#[cfg(target_os = "linux")]
pub(crate) use employer_decisions::experience::*;
mod company_shelf;
pub(crate) use company_shelf::*;
#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
mod employer_discovery;
#[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
pub(crate) use employer_discovery::{
    AssessmentPublicationVisit, DeferredCompanyVisit, DeferredDiscovery, DiscoveryEvidence,
    DiscoveryMatch, DiscoveryOwnerVisit, HeldAssessmentPublication,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct ApplicantSelection {
    pub(crate) applicant_id: Uuid,
    pub(crate) enrollment_generation: Uuid,
    pub(crate) selection_generation: Uuid,
}

/// The native enrollment owner holds the actual applicant, enrollment and active selection
/// against replacement until this guard drops. Loss of physical custody closes selection().
pub(crate) trait HeldApplicantSelection {
    fn original_profile(&self) -> &File;
    fn selection(&self) -> Result<ApplicantSelection, Unavailable>;
    /// The held selection for a guard which itself verifies the complete route
    /// immediately before and after its own facts. An owner which cannot leave
    /// the route out answers with the complete check.
    fn selection_between_route_checks(&self) -> Result<ApplicantSelection, Unavailable> {
        self.selection()
    }
    fn pending_continuity(&self) -> Option<Arc<dyn ApplicantContinuity>> {
        None
    }
    #[cfg(target_os = "linux")]
    fn assessment_writing_root(&self) -> Option<&File> {
        None
    }
    /// Lend the original company root only for the existing-only shelf read.
    #[cfg(target_os = "linux")]
    fn company_writing_root(&self) -> Option<&CompanyWritingRoot<'_>> {
        None
    }
    #[cfg(target_os = "linux")]
    fn company_review_owner(
        &self,
    ) -> Option<&crate::applicant_enrollment_bootstrap::linux::company_consent::OwnerBinding> {
        None
    }
    /// Lend the independently held writing owner for exactly the History purpose.
    #[cfg(target_os = "linux")]
    fn with_report_owner(
        &self,
        _access: crate::applicant_enrollment_bootstrap::linux::anchor::WritingAccess,
        _visit: &mut dyn FnMut(
            &crate::applicant_enrollment_bootstrap::linux::anchor::HeldWritingOwner<'_>,
        ) -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable> {
        Err(Unavailable)
    }
    /// Lend the independently held writing owner for one explicit employer decision or history visit.
    #[cfg(target_os = "linux")]
    fn with_exclusion_owner(
        &self,
        _access: crate::applicant_enrollment_bootstrap::linux::anchor::WritingAccess,
        _visit: &mut dyn FnMut(
            &crate::applicant_enrollment_bootstrap::linux::anchor::HeldWritingOwner<'_>,
        ) -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable> {
        Err(Unavailable)
    }
    /// A company draft is local to the already active Follow. A generic
    /// selection or another writing purpose cannot lend this owner.
    #[cfg(target_os = "linux")]
    fn with_open_application_owner(
        &self,
        _access: crate::applicant_enrollment_bootstrap::linux::anchor::WritingAccess,
        _visit: &mut dyn FnMut(
            &crate::applicant_enrollment_bootstrap::linux::anchor::HeldWritingOwner<'_>,
        ) -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable> {
        Err(Unavailable)
    }
    /// Lend only the original company-priority owner for an explicit priority visit.
    #[cfg(target_os = "linux")]
    fn with_company_priorities_owner(
        &self,
        _access: crate::applicant_enrollment_bootstrap::linux::anchor::WritingAccess,
        _visit: &mut dyn FnMut(
            &crate::applicant_enrollment_bootstrap::linux::anchor::HeldCompanyPrioritiesOwner<'_>,
        ) -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable> {
        Err(Unavailable)
    }

    /// Borrow both original stores only to read an earlier application from a decision.
    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    fn with_employer_application_history(
        &self,
        _visit: &mut DiscoveryOwnerVisit<'_>,
    ) -> Result<(), Unavailable> {
        Err(Unavailable)
    }

    /// Lend the same original writing directory only for passive discovery.
    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    fn with_discovery_owner(
        &self,
        _visit: &mut employer_discovery::DiscoveryOwnerVisit<'_>,
    ) -> Result<(), Unavailable> {
        Err(Unavailable)
    }

    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    fn with_campaign_application_owner(
        &self,
        _visit: &mut DiscoveryOwnerVisit<'_>,
    ) -> Result<(), Unavailable> {
        Err(Unavailable)
    }

    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    fn with_assessment_writer(
        &self,
        _visit: &mut AssessmentPublicationVisit<'_>,
    ) -> Result<(), Unavailable> {
        Err(Unavailable)
    }
}

/// A pending response may retain a deny-only witness, but never a selection
/// fence or authority to disclose anything after the synchronous hold ends.
pub(crate) trait ApplicantContinuity: Send + Sync {
    fn current(&self) -> bool;
}

/// The two named parts of one visit's check. Both are complete except that
/// `between_routes` leaves the applicant route to a guard which verifies it
/// immediately before and after. Nothing else may use that part.
#[derive(Clone, Copy)]
pub(crate) struct HeldChecks<'a> {
    pub(crate) full: &'a dyn Fn() -> Result<(), Unavailable>,
    #[cfg_attr(
        not(target_os = "linux"),
        expect(
            dead_code,
            reason = "Only the Linux stores verify the route themselves"
        )
    )]
    pub(crate) between_routes: &'a dyn Fn() -> Result<(), Unavailable>,
}

/// A visit which a private store checks at every file operation.
#[cfg(target_os = "linux")]
pub(crate) trait VisitCheck {
    /// Every fact of this visit, including the complete applicant route.
    fn current(&self) -> bool;
    /// Every fact except the applicant route. The caller verifies the route
    /// immediately before and after this call.
    fn current_between_routes(&self) -> bool;
}

/// A plain check has no part to leave out, so it is always asked in full.
#[cfg(target_os = "linux")]
impl<F: Fn() -> bool> VisitCheck for F {
    fn current(&self) -> bool {
        self()
    }
    fn current_between_routes(&self) -> bool {
        self()
    }
}

/// A visit whose two parts are composed from other checks.
#[cfg(target_os = "linux")]
pub(crate) struct VisitParts<F, B> {
    pub(crate) full: F,
    pub(crate) between_routes: B,
}

#[cfg(target_os = "linux")]
impl<F: Fn() -> bool, B: Fn() -> bool> VisitCheck for VisitParts<F, B> {
    fn current(&self) -> bool {
        (self.full)()
    }
    fn current_between_routes(&self) -> bool {
        (self.between_routes)()
    }
}

/// Two visits which must both hold, compared part by part.
#[cfg(target_os = "linux")]
pub(crate) struct BothVisits<'a>(pub(crate) &'a dyn VisitCheck, pub(crate) &'a dyn VisitCheck);

#[cfg(target_os = "linux")]
impl VisitCheck for BothVisits<'_> {
    fn current(&self) -> bool {
        self.0.current() && self.1.current()
    }
    fn current_between_routes(&self) -> bool {
        self.0.current_between_routes() && self.1.current_between_routes()
    }
}

pub(super) type Continuity = Option<Arc<dyn ApplicantContinuity>>;
fn remained_current(continuity: &Continuity) -> bool {
    continuity.as_ref().is_none_or(|witness| witness.current())
}

#[cfg(target_os = "linux")]
fn include_goal_continuity(
    continuity: Continuity,
    goal: &OriginalGoal,
) -> Result<Continuity, Unavailable> {
    use crate::applicant_enrollment_bootstrap::linux::anchor::OriginalContinuity;
    struct PendingGoal {
        applicant: Arc<dyn ApplicantContinuity>,
        goal: OriginalContinuity,
    }
    impl ApplicantContinuity for PendingGoal {
        fn current(&self) -> bool {
            self.applicant.current() && self.goal.current()
        }
    }
    let Some(applicant) = continuity else {
        return Ok(None);
    };
    Ok(Some(Arc::new(PendingGoal {
        applicant,
        goal: goal.observe_continuity()?,
    })))
}

/// A native purpose identifies the limited use of the current selection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApplicantPurpose {
    Capture,
    Feature(SavedGoalFeature),
    AssessmentHistory,
    #[cfg(target_os = "linux")]
    OpeningFacts,
    #[cfg(target_os = "linux")]
    OpeningReview,
    #[cfg(target_os = "linux")]
    OpeningCommit,
    #[cfg(target_os = "linux")]
    OpeningHistory,
    #[cfg(target_os = "linux")]
    CompanyShelf,
    #[cfg(target_os = "linux")]
    CompanyReview,
    #[cfg(target_os = "linux")]
    CompanyFollowCheck,
    PriorApplicationHistory,
    #[cfg(target_os = "linux")]
    OpenApplication,
    #[cfg(target_os = "linux")]
    CompanyPriorities,
    #[cfg(target_os = "linux")]
    SavedEmployerDecision,
    #[cfg(target_os = "linux")]
    EmployerDecisionHistory,
    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    EmployerApplicationHistory,
    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    EmployerDiscovery,
    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    CampaignApplication,
    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    OpeningRetire,
}

/// The callback borrows the native selection fence for its entire action.
/// A historical receipt or renderer-provided identity cannot issue this guard.
pub(crate) trait ApplicantAuthority: Send + Sync {
    fn permits(&self, purpose: ApplicantPurpose) -> bool;
    fn retire_on_loss(&self) -> bool {
        false
    }
    fn with_hold(
        &self,
        profile: &Path,
        goal: Uuid,
        visit: &mut dyn FnMut(&dyn HeldApplicantSelection) -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable>;
    fn with_purpose_hold(
        &self,
        purpose: ApplicantPurpose,
        profile: &Path,
        goal: Uuid,
        visit: &mut dyn FnMut(&dyn HeldApplicantSelection) -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable> {
        // The default visitor only has a selection, never an assessment grant.
        #[cfg(target_os = "linux")]
        if purpose.personal_opening()
            || matches!(
                purpose,
                ApplicantPurpose::CompanyShelf
                    | ApplicantPurpose::CompanyReview
                    | ApplicantPurpose::CompanyFollowCheck
                    | ApplicantPurpose::OpenApplication
                    | ApplicantPurpose::CompanyPriorities
                    | ApplicantPurpose::SavedEmployerDecision
                    | ApplicantPurpose::EmployerDecisionHistory
            )
        {
            return Err(Unavailable);
        }
        #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
        if matches!(
            purpose,
            ApplicantPurpose::EmployerDiscovery
                | ApplicantPurpose::CampaignApplication
                | ApplicantPurpose::EmployerApplicationHistory
        ) {
            return Err(Unavailable);
        }
        if !self.permits(purpose) {
            return Err(Unavailable);
        }
        self.with_hold(profile, goal, visit)
    }
}

#[cfg(target_os = "linux")]
impl ApplicantPurpose {
    fn personal_opening(self) -> bool {
        #[cfg(feature = "protected-employer-discovery")]
        if self == Self::OpeningRetire {
            return true;
        }
        matches!(
            self,
            Self::OpeningFacts | Self::OpeningReview | Self::OpeningCommit | Self::OpeningHistory
        )
    }

    #[cfg(feature = "protected-employer-discovery")]
    fn reads_discovery(self) -> bool {
        matches!(
            self,
            Self::EmployerDiscovery | Self::OpeningFacts | Self::OpeningReview
        )
    }

    #[cfg(feature = "protected-employer-discovery")]
    fn protects_opening(self) -> bool {
        self.reads_discovery() || matches!(self, Self::OpeningCommit | Self::CampaignApplication)
    }
}

pub(crate) struct SavedGoalApplicantIssuer(pub(crate) Arc<dyn ApplicantAuthority>);

pub(super) fn applicant_issuer<R: tauri::Runtime>(
    window: &WebviewWindow<R>,
    purpose: ApplicantPurpose,
) -> Option<Arc<dyn ApplicantAuthority>> {
    if window.label() != "main" {
        return None;
    }
    if let Some(issuer) = window.try_state::<SavedGoalApplicantIssuer>() {
        return issuer.0.permits(purpose).then(|| Arc::clone(&issuer.0));
    }
    #[cfg(target_os = "linux")]
    {
        let issuer =
            crate::applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority::new(
                window.path().app_config_dir().ok()?,
            );
        if issuer.permits(purpose) {
            return Some(Arc::new(issuer));
        }
    }
    None
}

pub(super) fn with_held_selection<T>(
    issuer: &dyn ApplicantAuthority,
    purpose: ApplicantPurpose,
    profile: &Path,
    goal: Uuid,
    action: impl FnOnce(&dyn HeldApplicantSelection) -> Result<T, Unavailable>,
) -> Result<T, Unavailable> {
    if !issuer.permits(purpose) {
        return Err(Unavailable);
    }
    let mut action = Some(action);
    let mut output = None;
    issuer.with_purpose_hold(purpose, profile, goal, &mut |held| {
        output = Some(action.take().ok_or(Unavailable)?(held)?);
        Ok(())
    })?;
    output.ok_or(Unavailable)
}

pub(super) fn checked_selection(
    held: &dyn HeldApplicantSelection,
    goal: &OriginalGoal,
) -> Result<ApplicantSelection, Unavailable> {
    goal.matches_profile(held.original_profile())?;
    issued_selection(held.selection()?)
}

/// The same facts for a guard which verifies the route around this call.
fn checked_selection_between_routes(
    held: &dyn HeldApplicantSelection,
    goal: &OriginalGoal,
) -> Result<ApplicantSelection, Unavailable> {
    goal.matches_profile(held.original_profile())?;
    issued_selection(held.selection_between_route_checks()?)
}

fn issued_selection(selection: ApplicantSelection) -> Result<ApplicantSelection, Unavailable> {
    if selection.applicant_id.is_nil()
        || selection.enrollment_generation.is_nil()
        || selection.selection_generation.is_nil()
    {
        return Err(Unavailable);
    }
    Ok(selection)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SavedGoalFeature {
    VerifiedOpenings,
    FollowedCompanies,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FeatureParent {
    SavedGoal,
    PersonAgent { session: Uuid },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FeatureChild {
    feature: SavedGoalFeature,
    parent: FeatureParent,
    parent_generation: Uuid,
}

impl FeatureChild {
    pub(super) fn is_verified_opening(&self) -> bool {
        self.feature == SavedGoalFeature::VerifiedOpenings
    }
}

#[cfg_attr(
    not(target_os = "linux"),
    expect(
        dead_code,
        reason = "Only the original Linux readers consume the full held identity and file context"
    )
)]
pub(crate) struct HeldSavedGoal<'a> {
    pub(crate) window_instance: Uuid,
    pub(crate) child_generation: Uuid,
    pub(crate) profile: &'a Path,
    pub(crate) original_profile: &'a File,
    pub(super) checks: HeldChecks<'a>,
    pub(crate) goal: &'a Goal,
    pub(crate) applicant: ApplicantSelection,
    pub(crate) parent_generation: Uuid,
    pub(crate) assessment_history_allowed: bool,
    #[cfg(target_os = "linux")]
    pub(crate) assessment_facts_allowed: bool,
    #[cfg(target_os = "linux")]
    pub(super) assessment_directory: Option<&'a File>,
    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    pub(super) discovery_selection: Option<&'a dyn HeldApplicantSelection>,
    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    pub(super) application_selection: Option<&'a dyn HeldApplicantSelection>,
    #[cfg(all(target_os = "linux", feature = "protected-employer-discovery"))]
    pub(super) publication_selection: Option<&'a dyn HeldApplicantSelection>,
    pub(super) continuity: Continuity,
    #[cfg(test)]
    pub(crate) parent: FeatureParent,
}

impl HeldSavedGoal<'_> {
    /// Borrow the original enrolled directory for this decision or its History only.
    #[cfg(target_os = "linux")]
    pub(crate) fn assessment_root(&self) -> Result<&File, Unavailable> {
        self.check_current()?;
        self.assessment_directory.ok_or(Unavailable)
    }

    /// Call inside the feature's own final admission, before its database commit
    /// or other authorized effect, while its original domain objects are held.
    pub(crate) fn check_current(&self) -> Result<(), Unavailable> {
        (self.checks.full)()
    }
}

#[cfg(target_os = "linux")]
impl VisitCheck for HeldSavedGoal<'_> {
    fn current(&self) -> bool {
        self.check_current().is_ok()
    }
    fn current_between_routes(&self) -> bool {
        (self.checks.between_routes)().is_ok()
    }
}

/// A live original entry can independently report a failed feature read.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FeatureReadFailure {
    StaleParent,
    DomainUnavailable,
}

/// No serializer or public constructor. Only this process can return the original result.
#[cfg(target_os = "linux")]
pub(crate) struct PendingFeatureRead<T> {
    caller: Caller,
    feature: SavedGoalFeature,
    purpose: ApplicantPurpose,
    child: Uuid,
    value: T,
    continuity: Continuity,
}

impl Entries {
    pub(super) fn with_applicant_route<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        issuer: &dyn ApplicantAuthority,
        purpose: ApplicantPurpose,
        action: impl FnOnce(
            &Entry,
            ApplicantSelection,
            &Goal,
            &dyn HeldApplicantSelection,
            &dyn Fn() -> Result<(), Unavailable>,
            Continuity,
        ) -> Result<(T, Option<(Uuid, Route)>), Unavailable>,
    ) -> Result<T, Unavailable> {
        self.with_applicant_route_checks(
            caller,
            handle,
            issuer,
            purpose,
            |entry, applicant, goal, selected, full, _, continuity| {
                action(entry, applicant, goal, selected, full, continuity)
            },
        )
    }

    /// Retain the full original route check and expose its non-reentrant
    /// physical witness only for callers that need another held pager.
    pub(super) fn with_applicant_route_checks<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        issuer: &dyn ApplicantAuthority,
        purpose: ApplicantPurpose,
        action: impl FnOnce(
            &Entry,
            ApplicantSelection,
            &Goal,
            &dyn HeldApplicantSelection,
            &dyn Fn() -> Result<(), Unavailable>,
            HeldChecks<'_>,
            Continuity,
        ) -> Result<(T, Option<(Uuid, Route)>), Unavailable>,
    ) -> Result<T, Unavailable> {
        let original = self.get(caller, handle)?;
        let selected = original.applicant.ok_or(Unavailable)?;
        if !issuer.permits(purpose) {
            return Err(Unavailable);
        }
        let mut changed = None;
        let mut visited = false;
        let mut completed = false;
        let mut continuity = None;
        let lost = Cell::new(false);
        let result =
            with_held_selection(issuer, purpose, &caller.profile, original.goal.id, |held| {
                visited = true;
                continuity = held.pending_continuity();
                // Enrollment selection, navigation, then original goal. The consumer obtains its
                // own storage guards inside this scope. Publish a route change only after all checks.
                let mut state = self.0.lock().map_err(|_| Unavailable)?;
                let entry = state
                    .entry
                    .as_mut()
                    .filter(|entry| {
                        entry.handle == handle
                            && entry.caller == *caller
                            && entry.window_instance == original.window_instance
                            && entry.applicant == Some(selected)
                    })
                    .ok_or(Unavailable)?;
                #[cfg(target_os = "linux")]
                {
                    continuity = include_goal_continuity(continuity.take(), &original.goal)
                        .inspect_err(|_| lost.set(true))?;
                }
                let same_selection = |checked: Result<ApplicantSelection, Unavailable>| {
                    let same = checked.is_ok_and(|actual| actual == selected)
                        && remained_current(&continuity);
                    if !same {
                        lost.set(true);
                    }
                    same
                };
                let current = || same_selection(checked_selection(held, &original.goal));
                if !current() {
                    return Err(Unavailable);
                }
                let action_invoked = Cell::new(false);
                let action_succeeded = Cell::new(false);
                let outcome =
                    original
                        .goal
                        .read_with_held_witness(current, |goal, check_file, held_file| {
                            if goal != original.opened {
                                return Err(Unavailable);
                            }
                            let recheck = || {
                                if !current() {
                                    return Err(Unavailable);
                                }
                                check_file().inspect_err(|_| lost.set(true))
                            };
                            let recheck_held = || {
                                #[cfg(all(
                                    target_os = "linux",
                                    feature = "protected-employer-discovery"
                                ))]
                                if purpose.protects_opening() {
                                    if !continuity.as_ref().is_some_and(|witness| witness.current())
                                    {
                                        lost.set(true);
                                        return Err(Unavailable);
                                    }
                                    return held_file().inspect_err(|_| lost.set(true));
                                }
                                if !current() {
                                    return Err(Unavailable);
                                }
                                held_file().inspect_err(|_| lost.set(true))
                            };
                            let held_between_routes = || {
                                #[cfg(all(
                                    target_os = "linux",
                                    feature = "protected-employer-discovery"
                                ))]
                                if purpose.protects_opening() {
                                    // This held check already leaves the route out.
                                    return recheck_held();
                                }
                                if !same_selection(checked_selection_between_routes(
                                    held,
                                    &original.goal,
                                )) {
                                    return Err(Unavailable);
                                }
                                held_file().inspect_err(|_| lost.set(true))
                            };
                            recheck()?;
                            action_invoked.set(true);
                            let result = action(
                                entry,
                                selected,
                                &goal,
                                held,
                                &recheck,
                                HeldChecks {
                                    full: &recheck_held,
                                    between_routes: &held_between_routes,
                                },
                                continuity.clone(),
                            );
                            action_succeeded.set(result.is_ok());
                            recheck()?;
                            result
                        });
                if outcome.is_err() && (!action_invoked.get() || action_succeeded.get()) {
                    lost.set(true);
                }
                // A retryable domain failure does not invalidate an otherwise
                // current selection. Recheck even when the domain returned failure.
                if !current() {
                    return Err(Unavailable);
                }
                let (value, change) = outcome?;
                if let Some((handle, route)) = change {
                    entry.retire_entry_reviews();
                    entry.handle = handle;
                    entry.route = route;
                    changed = Some(handle);
                }
                completed = true;
                Ok(value)
            });
        if result.is_err() {
            if let Some(changed) = changed {
                self.leave(caller, changed)?;
            } else if issuer.retire_on_loss()
                && (!visited || lost.get() || completed || !remained_current(&continuity))
            {
                self.retire_applicant(caller, handle)?;
            }
        }
        result
    }

    fn retire_applicant(&self, caller: &Caller, handle: Uuid) -> Result<(), Unavailable> {
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        if let Some(entry) = state
            .entry
            .as_mut()
            .filter(|entry| entry.handle == handle && entry.caller == *caller)
        {
            entry.retire_entry_reviews();
            entry.applicant = None;
        }
        Ok(())
    }

    #[cfg(all(test, target_os = "linux"))]
    fn change_feature(
        &self,
        caller: &Caller,
        handle: Uuid,
        feature: SavedGoalFeature,
        returning: bool,
        issuer: &dyn ApplicantAuthority,
    ) -> Result<Uuid, Unavailable> {
        self.change_feature_pending(caller, handle, feature, returning, issuer)
            .map(|(handle, _)| handle)
    }

    fn change_feature_pending(
        &self,
        caller: &Caller,
        handle: Uuid,
        feature: SavedGoalFeature,
        returning: bool,
        issuer: &dyn ApplicantAuthority,
    ) -> Result<(Uuid, Continuity), Unavailable> {
        self.with_applicant_route(
            caller,
            handle,
            issuer,
            ApplicantPurpose::Feature(feature),
            |entry, _, _, _, _, continuity| {
                let route = if returning {
                    let Route::Feature(child) = entry.route else {
                        return Err(Unavailable);
                    };
                    if child.feature != feature {
                        return Err(Unavailable);
                    }
                    match child.parent {
                        FeatureParent::SavedGoal => Route::Direct,
                        FeatureParent::PersonAgent { session } => Route::Agent { session },
                    }
                } else {
                    let parent = match (&entry.route, feature) {
                        (Route::Direct, _) => FeatureParent::SavedGoal,
                        (Route::Agent { session }, SavedGoalFeature::VerifiedOpenings) => {
                            FeatureParent::PersonAgent { session: *session }
                        }
                        _ => return Err(Unavailable),
                    };
                    Route::Feature(FeatureChild {
                        feature,
                        parent,
                        parent_generation: handle,
                    })
                };
                let handle = Uuid::new_v4();
                Ok(((handle, continuity), Some((handle, route))))
            },
        )
    }
}

#[cfg(target_os = "linux")]
impl Entries {
    #[cfg(test)]
    fn with_feature_for<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        feature: SavedGoalFeature,
        issuer: &dyn ApplicantAuthority,
        action: impl FnOnce(&HeldSavedGoal<'_>) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.with_feature_purpose_for(
            caller,
            handle,
            feature,
            ApplicantPurpose::Feature(feature),
            issuer,
            action,
        )
    }

    fn with_feature_purpose_for<T>(
        &self,
        caller: &Caller,
        handle: Uuid,
        feature: SavedGoalFeature,
        purpose: ApplicantPurpose,
        issuer: &dyn ApplicantAuthority,
        action: impl FnOnce(&HeldSavedGoal<'_>) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        // A different operation cannot borrow a feature’s original navigation grant.
        let opening_only =
            purpose.personal_opening() || purpose == ApplicantPurpose::AssessmentHistory;
        #[cfg(feature = "protected-employer-discovery")]
        let opening_only = opening_only || purpose.protects_opening();
        if !(purpose == ApplicantPurpose::Feature(feature)
            || (opening_only && feature == SavedGoalFeature::VerifiedOpenings))
            || !issuer.permits(ApplicantPurpose::Feature(feature))
        {
            return Err(Unavailable);
        }
        self.with_applicant_route_checks(
            caller,
            handle,
            issuer,
            purpose,
            |entry, applicant, goal, selection, full, held_file, continuity| {
                // These features lend no store guard which verifies the route
                // itself, so both parts stay complete.
                let whole = HeldChecks {
                    full,
                    between_routes: full,
                };
                // Outer route checks bracket the operation. Nested prepared
                // readers must not re-enter the original goal pager.
                #[cfg(feature = "protected-employer-discovery")]
                let checks = if purpose.protects_opening() {
                    if continuity.is_none() {
                        return Err(Unavailable);
                    }
                    held_file
                } else {
                    whole
                };
                #[cfg(not(feature = "protected-employer-discovery"))]
                let checks = {
                    let _ = held_file;
                    whole
                };
                let Route::Feature(child) = entry.route else {
                    return Err(Unavailable);
                };
                if child.feature != feature {
                    return Err(Unavailable);
                }
                let assessment_directory = match purpose {
                    ApplicantPurpose::OpeningCommit | ApplicantPurpose::OpeningHistory => {
                        Some(selection.assessment_writing_root().ok_or(Unavailable)?)
                    }
                    _ => None,
                };
                if purpose.personal_opening() && continuity.is_none() {
                    return Err(Unavailable);
                }
                action(&HeldSavedGoal {
                    assessment_directory,
                    assessment_facts_allowed: matches!(
                        purpose,
                        ApplicantPurpose::OpeningFacts
                            | ApplicantPurpose::OpeningReview
                            | ApplicantPurpose::OpeningCommit
                    ),
                    window_instance: entry.window_instance,
                    child_generation: entry.handle,
                    profile: &entry.caller.profile,
                    original_profile: selection.original_profile(),
                    #[cfg(feature = "protected-employer-discovery")]
                    discovery_selection: purpose.reads_discovery().then_some(selection),
                    #[cfg(feature = "protected-employer-discovery")]
                    application_selection: (purpose == ApplicantPurpose::CampaignApplication)
                        .then_some(selection),
                    #[cfg(feature = "protected-employer-discovery")]
                    publication_selection: (purpose == ApplicantPurpose::OpeningCommit)
                        .then_some(selection),
                    checks,
                    goal,
                    applicant,
                    parent_generation: child.parent_generation,
                    assessment_history_allowed: issuer.permits(ApplicantPurpose::AssessmentHistory),
                    continuity,
                    #[cfg(test)]
                    parent: child.parent,
                })
                .map(|value| (value, None))
            },
        )
    }

    fn read_issuer(
        &self,
        window: &WebviewWindow,
        caller: &Caller,
        child: Uuid,
        purpose: ApplicantPurpose,
    ) -> Result<Arc<dyn ApplicantAuthority>, FeatureReadFailure> {
        if let Some(issuer) = applicant_issuer(window, purpose) {
            return Ok(issuer);
        }
        self.retire_unavailable_read_issuer(caller, child, purpose)
            .map_err(|_| FeatureReadFailure::StaleParent)?;
        Err(FeatureReadFailure::StaleParent)
    }

    fn retire_unavailable_read_issuer(
        &self,
        caller: &Caller,
        handle: Uuid,
        purpose: ApplicantPurpose,
    ) -> Result<(), Unavailable> {
        let active = purpose == ApplicantPurpose::Feature(SavedGoalFeature::VerifiedOpenings)
            || purpose.personal_opening();
        #[cfg(feature = "protected-employer-discovery")]
        let active = active || purpose.protects_opening();
        if !active {
            return Ok(());
        }
        let mut state = self.0.lock().map_err(|_| Unavailable)?;
        if let Some(entry) = state.entry.as_mut().filter(|entry| {
            entry.handle == handle && entry.caller == *caller
                && matches!(entry.route, Route::Feature(child) if child.feature == SavedGoalFeature::VerifiedOpenings)
        }) {
            entry.retire_entry_reviews();
            entry.applicant = None;
        }
        Ok(())
    }

    pub(crate) fn compute_feature<T>(
        &self,
        window: &WebviewWindow,
        child: Uuid,
        feature: SavedGoalFeature,
        purpose: ApplicantPurpose,
        compute: impl FnOnce(&HeldSavedGoal<'_>) -> Result<T, Unavailable>,
    ) -> Result<PendingFeatureRead<Result<T, Unavailable>>, FeatureReadFailure> {
        let caller = Caller::from_window(window).map_err(|_| FeatureReadFailure::StaleParent)?;
        let issuer = self.read_issuer(window, &caller, child, purpose)?;
        // Carry the actual purpose into both visits. Keep domain failures inside their scope.
        self.compute_with_purpose(caller, child, feature, purpose, issuer.as_ref(), |held| {
            Ok(compute(held))
        })
        .map_err(|_| FeatureReadFailure::StaleParent)
    }

    #[cfg(test)]
    fn compute_read_for<T>(
        &self,
        caller: Caller,
        child: Uuid,
        feature: SavedGoalFeature,
        issuer: &dyn ApplicantAuthority,
        compute: impl FnOnce(&HeldSavedGoal<'_>) -> Result<T, Unavailable>,
    ) -> Result<PendingFeatureRead<Result<T, Unavailable>>, FeatureReadFailure> {
        // Keep a domain failure inside the protected operation so that its
        // original goal, applicant and final release are still rechecked.
        self.compute_for(caller, child, feature, issuer, |held| Ok(compute(held)))
            .map_err(|_| FeatureReadFailure::StaleParent)
    }

    #[cfg(test)]
    fn compute_for<T>(
        &self,
        caller: Caller,
        child: Uuid,
        feature: SavedGoalFeature,
        issuer: &dyn ApplicantAuthority,
        compute: impl FnOnce(&HeldSavedGoal<'_>) -> Result<T, Unavailable>,
    ) -> Result<PendingFeatureRead<T>, Unavailable> {
        self.compute_with_purpose(
            caller,
            child,
            feature,
            ApplicantPurpose::Feature(feature),
            issuer,
            compute,
        )
    }

    fn compute_with_purpose<T>(
        &self,
        caller: Caller,
        child: Uuid,
        feature: SavedGoalFeature,
        purpose: ApplicantPurpose,
        issuer: &dyn ApplicantAuthority,
        compute: impl FnOnce(&HeldSavedGoal<'_>) -> Result<T, Unavailable>,
    ) -> Result<PendingFeatureRead<T>, Unavailable> {
        let (value, continuity) =
            self.with_feature_purpose_for(&caller, child, feature, purpose, issuer, |held| {
                Ok((compute(held)?, held.continuity.clone()))
            })?;
        Ok(PendingFeatureRead {
            caller,
            feature,
            purpose,
            child,
            value,
            continuity,
        })
    }

    pub(crate) fn release_feature<T, R>(
        &self,
        window: &WebviewWindow,
        feature: SavedGoalFeature,
        purpose: ApplicantPurpose,
        pending: PendingFeatureRead<Result<T, Unavailable>>,
        release: impl FnOnce(&HeldSavedGoal<'_>, T) -> Result<R, Unavailable>,
    ) -> Result<R, FeatureReadFailure> {
        let caller = Caller::from_window(window).map_err(|_| FeatureReadFailure::StaleParent)?;
        if pending.purpose != purpose || pending.caller != caller || pending.feature != feature {
            return Err(FeatureReadFailure::StaleParent);
        }
        let issuer = self.read_issuer(window, &caller, pending.child, purpose)?;
        self.release_read_for(&caller, feature, pending, issuer.as_ref(), release)
    }

    fn release_read_for<T, R>(
        &self,
        caller: &Caller,
        feature: SavedGoalFeature,
        pending: PendingFeatureRead<Result<T, Unavailable>>,
        issuer: &dyn ApplicantAuthority,
        release: impl FnOnce(&HeldSavedGoal<'_>, T) -> Result<R, Unavailable>,
    ) -> Result<R, FeatureReadFailure> {
        self.release_for(caller, feature, pending, issuer, |held, computed| {
            Ok(computed.and_then(|value| release(held, value)))
        })
        .map_err(|_| FeatureReadFailure::StaleParent)?
        .map_err(|_| FeatureReadFailure::DomainUnavailable)
    }

    fn release_for<T, R>(
        &self,
        caller: &Caller,
        feature: SavedGoalFeature,
        pending: PendingFeatureRead<T>,
        issuer: &dyn ApplicantAuthority,
        release: impl FnOnce(&HeldSavedGoal<'_>, T) -> Result<R, Unavailable>,
    ) -> Result<R, Unavailable> {
        if caller != &pending.caller || feature != pending.feature {
            return Err(Unavailable);
        }
        let child = pending.child;
        if !remained_current(&pending.continuity) {
            self.retire_applicant(caller, child)?;
            return Err(Unavailable);
        }
        let result = self.with_feature_purpose_for(
            caller,
            child,
            feature,
            pending.purpose,
            issuer,
            |held| {
                if !remained_current(&pending.continuity) {
                    return Err(Unavailable);
                }
                let value = release(held, pending.value)?;
                if !remained_current(&pending.continuity) {
                    return Err(Unavailable);
                }
                Ok(value)
            },
        );
        if !remained_current(&pending.continuity) {
            self.retire_applicant(caller, child)?;
            return Err(Unavailable);
        }
        result
    }
}

async fn navigate(
    window: WebviewWindow,
    entries: &Arc<Entries>,
    input: EntryInput,
    feature: SavedGoalFeature,
    returning: bool,
) -> Result<String, Unavailable> {
    let caller = Caller::from_window(&window)?;
    let parent = handle(input)?;
    let issuer =
        applicant_issuer(&window, ApplicantPurpose::Feature(feature)).ok_or(Unavailable)?;
    let _turn = entries.company_turn().await?;
    if Caller::from_window(&window)? != caller {
        return Err(Unavailable);
    }
    let entries = Arc::clone(entries);
    let worker = Arc::clone(&entries);
    let worker_caller = caller.clone();
    let (next, continuity) = tauri::async_runtime::spawn_blocking(move || {
        worker.change_feature_pending(&worker_caller, parent, feature, returning, issuer.as_ref())
    })
    .await
    .map_err(|_| Unavailable)??;
    let release = || {
        let returning_caller = Caller::from_window(&window)?;
        if caller != returning_caller || !remained_current(&continuity) {
            return Err(Unavailable);
        }
        // A replacement may have won while the native transition was off-thread.
        let issuer =
            applicant_issuer(&window, ApplicantPurpose::Feature(feature)).ok_or(Unavailable)?;
        entries.with_applicant_route(
            &returning_caller,
            next,
            issuer.as_ref(),
            ApplicantPurpose::Feature(feature),
            |_, _, _, _, _, _| {
                if !remained_current(&continuity) {
                    return Err(Unavailable);
                }
                Ok((next.to_string(), None))
            },
        )
    };
    let result = release().and_then(|next| {
        remained_current(&continuity)
            .then_some(next)
            .ok_or(Unavailable)
    });
    if result.is_err() {
        entries.leave(&caller, next)?;
    }
    result
}

#[tauri::command]
pub(crate) async fn enter_verified_openings(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    navigate(
        window,
        &state,
        input,
        SavedGoalFeature::VerifiedOpenings,
        false,
    )
    .await
}
#[tauri::command]
pub(crate) async fn return_from_verified_openings(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    navigate(
        window,
        &state,
        input,
        SavedGoalFeature::VerifiedOpenings,
        true,
    )
    .await
}
#[tauri::command]
pub(crate) async fn enter_followed_companies(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    navigate(
        window,
        &state,
        input,
        SavedGoalFeature::FollowedCompanies,
        false,
    )
    .await
}
#[tauri::command]
pub(crate) async fn return_from_followed_companies(
    window: WebviewWindow,
    state: State<'_, Arc<Entries>>,
    input: EntryInput,
) -> Result<String, Unavailable> {
    navigate(
        window,
        &state,
        input,
        SavedGoalFeature::FollowedCompanies,
        true,
    )
    .await
}

#[cfg(all(test, target_os = "linux"))]
mod tests;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use tests::{
    PersonalOpeningEvidence, assert_company_shelf_fresh_child, assert_company_shelf_wire,
    assert_first_public_routes, assert_personal_opening_cycle,
    assert_personal_opening_directory_capacity, company_shelf_and_action,
    with_first_public_reply_fixture, write_personal_opening_cycle,
};

#[cfg(all(test, target_os = "linux"))]
mod company_priorities_authority_tests {
    use super::*;

    #[test]
    fn a_generic_applicant_hold_cannot_start_a_priority_visit_even_if_it_advertises_the_purpose() {
        struct BroadIssuer<'a>(&'a std::sync::atomic::AtomicBool);

        impl ApplicantAuthority for BroadIssuer<'_> {
            fn permits(&self, _: ApplicantPurpose) -> bool {
                true
            }

            fn with_hold(
                &self,
                _: &Path,
                _: Uuid,
                _: &mut dyn FnMut(&dyn HeldApplicantSelection) -> Result<(), Unavailable>,
            ) -> Result<(), Unavailable> {
                self.0.store(true, std::sync::atomic::Ordering::Relaxed);
                Err(Unavailable)
            }
        }

        let generic_entered = std::sync::atomic::AtomicBool::new(false);
        let issuer = BroadIssuer(&generic_entered);
        assert!(issuer.permits(ApplicantPurpose::CompanyPriorities));
        assert!(
            issuer
                .with_purpose_hold(
                    ApplicantPurpose::CompanyPriorities,
                    Path::new("unused"),
                    Uuid::new_v4(),
                    &mut |_| panic!("a generic applicant hold cannot lend the original company"),
                )
                .is_err()
        );
        assert!(!generic_entered.load(std::sync::atomic::Ordering::Relaxed));
    }
}
