//! Release a passive verified opening only from this native child and its original Campaign snapshot.
use super::super::public_opening_request::Read;
use super::{
    Discovery, PageOwner, assessment, employer_search::EmployerDecisions, page_from_snapshot,
    preview_from_snapshot, proof_key,
};
use crate::{
    campaign::{self, Error, Result},
    saved_goal_entries::{
        ApplicantPurpose, Entries, FeatureReadFailure, HeldSavedGoal, SavedGoalFeature, Unavailable,
    },
};
use std::sync::Arc;
use tauri::{Manager, WebviewWindow, ipc::Response};
use uuid::Uuid;

#[derive(Eq, PartialEq)]
struct ResolvedRead {
    outcome: PublicReadOutcome,
    binding: Option<String>,
}

fn with_discovery<T>(
    held: &HeldSavedGoal<'_>,
    request: &Read,
    action: impl FnOnce(Option<&dyn EmployerDecisions>) -> std::result::Result<T, Unavailable>,
) -> std::result::Result<T, Unavailable> {
    #[cfg(feature = "protected-employer-discovery")]
    if matches!(request, Read::Search(_) | Read::Preview(_)) {
        return held.with_employer_decisions(|policy| action(Some(policy)));
    }
    #[cfg(not(feature = "protected-employer-discovery"))]
    let _ = (held, request);
    action(None)
}

fn page_owner(held: &HeldSavedGoal<'_>) -> PageOwner {
    PageOwner {
        child: held.child_generation,
        parent_generation: held.parent_generation,
        applicant: held.applicant.applicant_id,
        enrollment_generation: held.applicant.enrollment_generation,
        selection_generation: held.applicant.selection_generation,
    }
}

fn project(
    held: &HeldSavedGoal<'_>,
    request: &Read,
    original: Option<(&rusqlite::Connection, crate::store_file::Witness)>,
    decisions: Option<&dyn EmployerDecisions>,
) -> Result<ResolvedRead> {
    if !held.assessment_history_allowed
        && (!matches!(request, Read::Search(_) | Read::Preview(_)) || original.is_none())
    {
        return Err(Error::ReviewUnavailable);
    }
    let owner = page_owner(held);
    let mut binding = None;
    let mut source = || -> Result<Option<super::Snapshot>> {
        let discovery = decisions.map(|policy| Discovery { owner, policy });
        let Some((db, witness)) = original else {
            // Even a genuinely absent Campaign file requires current decision custody.
            binding = decisions
                .map(|policy| {
                    proof_key(&(
                        "protected-empty-campaign-v1",
                        owner,
                        held.goal,
                        policy.binding(),
                    ))
                })
                .transpose()?;
            return Ok(None);
        };
        // No other goal's private label is admitted by this grant.
        let snapshot = super::project_snapshot(
            db,
            witness,
            held.goal.clone(),
            campaign::now(),
            None,
            discovery,
        )?;
        binding.clone_from(&snapshot.discovery_binding);
        Ok(Some(snapshot))
    };
    let wire = match request {
        Read::Search(input) => {
            serde_json::to_string(&page_from_snapshot(source()?, input.clone(), Some(owner))?)
        }
        Read::Preview(input) => {
            serde_json::to_string(&preview_from_snapshot(source()?, input.clone())?)
        }
        Read::History { continuation } => {
            let goal = Uuid::parse_str(&held.goal.id).map_err(|_| Error::ReviewUnavailable)?;
            serde_json::to_string(&assessment::history_page(
                original,
                goal,
                assessment::PersonAuthority::from_entry(held),
                owner,
                continuation.as_ref(),
            )?)
        }
        Read::Check { original: request } => {
            let goal = Uuid::parse_str(&held.goal.id).map_err(|_| Error::ReviewUnavailable)?;
            let receipt = match original {
                Some((db, workspace)) => assessment::read_exact(
                    db,
                    workspace,
                    assessment::PersonAuthority::from_entry(held),
                    goal,
                    request,
                )?,
                None => None,
            };
            serde_json::to_string(&receipt)
        }
    }
    .map_err(|_| Error::StoreUnavailable)?;
    Ok(ResolvedRead {
        outcome: PublicReadOutcome::Answer(wire),
        binding,
    })
}

/// Only a positively verified existing Campaign snapshot can close a cursor.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum PublicReadOutcome {
    Answer(String),
    StaleCursor,
}

impl PublicReadOutcome {
    fn into_wire(self) -> Result<String> {
        match self {
            Self::Answer(wire) => Ok(wire),
            Self::StaleCursor => Err(Error::StaleRevision),
        }
    }
}

mod supported {
    use super::*;
    use crate::applicant_enrollment_bootstrap::linux::anchor::OriginalContinuity;
    use private_sqlite::{PrivateStore, read_snapshot_with_file_check};
    use std::{
        fs::{File, OpenOptions},
        io::ErrorKind,
        os::{
            fd::{AsFd, AsRawFd},
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
        path::{Path, PathBuf},
    };

    pub(super) struct OriginalCampaign {
        parent: File,
        main: Option<File>,
        continuity: OriginalContinuity,
    }

    fn child_path(profile: &File, leaf: &str) -> PathBuf {
        Path::new("/proc/self/fd")
            .join(profile.as_raw_fd().to_string())
            .join(leaf)
    }
    fn absent(profile: &File) -> bool {
        ["", "-journal", "-wal", "-shm"].iter().all(|suffix| {
            child_path(profile, &format!("{}{suffix}", campaign::FILE))
                .symlink_metadata()
                .is_err_and(|e| e.kind() == ErrorKind::NotFound)
        })
    }

    impl OriginalCampaign {
        pub(super) fn current(&self) -> bool {
            self.continuity.current()
        }

        pub(super) fn pin(held: &HeldSavedGoal<'_>) -> std::result::Result<Self, Unavailable> {
            held.check_current()?;
            let original = Self::open(held.profile, held.original_profile)?;
            if !held.assessment_history_allowed && original.main.is_none() {
                return Err(Unavailable);
            }
            held.check_current()?;
            Ok(original)
        }

        fn open(profile: &Path, original_profile: &File) -> std::result::Result<Self, Unavailable> {
            let parent = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_NOFOLLOW | libc::O_DIRECTORY)
                .open(profile.parent().ok_or(Unavailable)?)
                .map_err(|_| Unavailable)?;
            let main = match OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
                .open(child_path(original_profile, campaign::FILE))
            {
                Ok(main) => Some(main),
                Err(e) if e.kind() == ErrorKind::NotFound && absent(original_profile) => None,
                Err(_) => return Err(Unavailable),
            };
            let continuity = OriginalContinuity::new().map_err(|_| Unavailable)?;
            for original in [&parent, original_profile].into_iter().chain(main.iter()) {
                continuity
                    .observe(original, false)
                    .map_err(|_| Unavailable)?;
            }
            Ok(Self {
                parent,
                main,
                continuity,
            })
        }

        pub(super) fn read(
            &self,
            held: &HeldSavedGoal<'_>,
            request: &Read,
            decisions: Option<&dyn EmployerDecisions>,
            expected: Option<&ResolvedRead>,
        ) -> std::result::Result<ResolvedRead, Unavailable> {
            self.with_snapshot(
                held.profile,
                held.original_profile,
                || held.check_current(),
                |original| {
                    let outcome = match project(held, request, original, decisions) {
                        Ok(read) => read,
                        Err(Error::StaleRevision)
                            if original.is_some()
                                && matches!(request, Read::Search(input) if input.continuation.is_some()) =>
                        {
                            ResolvedRead { outcome: PublicReadOutcome::StaleCursor, binding: None }
                        }
                        Err(_) => return Err(Unavailable),
                    };
                    // A newly closed cursor can safely request an explicit restart.
                    // A different positive result cannot replace the original computation.
                    if outcome.outcome != PublicReadOutcome::StaleCursor
                        && expected.is_some_and(|previous| previous != &outcome)
                    {
                        return Err(Unavailable);
                    }
                    Ok(outcome)
                },
            )
        }

        fn with_snapshot<T>(
            &self,
            profile: &Path,
            original_profile: &File,
            current: impl Fn() -> std::result::Result<(), Unavailable>,
            project: impl FnOnce(
                Option<(&rusqlite::Connection, crate::store_file::Witness)>,
            ) -> std::result::Result<T, Unavailable>,
        ) -> std::result::Result<T, Unavailable> {
            self.with_snapshot_checked(profile, original_profile, current, |original, _| {
                project(original)
            })
        }

        pub(super) fn with_snapshot_checked<T>(
            &self,
            profile: &Path,
            original_profile: &File,
            current: impl Fn() -> std::result::Result<(), Unavailable>,
            project: impl FnOnce(
                Option<(&rusqlite::Connection, crate::store_file::Witness)>,
                &dyn Fn() -> std::result::Result<(), Unavailable>,
            ) -> std::result::Result<T, Unavailable>,
        ) -> std::result::Result<T, Unavailable> {
            let current = || {
                if !self.continuity.current() {
                    return Err(Unavailable);
                }
                current()
            };
            current()?;
            let Some(main) = &self.main else {
                if !absent(original_profile) {
                    return Err(Unavailable);
                }
                let check = || {
                    current()?;
                    if !absent(original_profile) {
                        return Err(Unavailable);
                    }
                    Ok(())
                };
                let wire = project(None, &check)?;
                check()?;
                return Ok(wire);
            };
            let root = original_profile.metadata().map_err(|_| Unavailable)?;
            let leaf = main.metadata().map_err(|_| Unavailable)?;
            let witness = ((root.dev(), root.ino()), (leaf.dev(), leaf.ino()));
            let original = PrivateStore {
                root_path: profile.parent().ok_or(Unavailable)?,
                root: self.parent.as_fd(),
                directory_name: profile
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or(Unavailable)?,
                directory: original_profile.as_fd(),
                leaf_name: campaign::FILE,
                leaf: main.as_fd(),
            };
            read_snapshot_with_file_check(
                original,
                || current().is_ok(),
                |db, verify| {
                    campaign::validate_campaign_store(db).map_err(|_| Unavailable)?;
                    let check = || {
                        verify().map_err(|_| Unavailable)?;
                        current()
                    };
                    let wire = project(Some((db, witness)), &check)?;
                    check()?;
                    Ok(wire)
                },
            )
        }
    }
    #[cfg(test)]
    mod scanner_tests {
        include!("public_opening_scanner_tests.rs");
    }
}

/// Hold the actual original Campaign across a two-step personal review. No SQLite
/// connection survives a user interaction; each use reads the pinned original.
pub(super) struct PinnedAssessmentSource {
    original: supported::OriginalCampaign,
    reference: String,
    pub(super) workspace: crate::store_file::Witness,
    pub(super) observation: crate::vacancy_assessment::official_observation::OfficialObservation,
}

impl PinnedAssessmentSource {
    pub(super) fn current(&self) -> bool {
        self.original.current()
            && super::positive_age(campaign::now(), self.observation.observed_at)
    }

    pub(super) fn reference(&self) -> &str {
        &self.reference
    }

    pub(super) fn pin(held: &HeldSavedGoal<'_>, reference: String, at: i64) -> Result<Self> {
        let original =
            supported::OriginalCampaign::pin(held).map_err(|_| Error::ReviewUnavailable)?;
        let (workspace, observation) = AssessmentAccess::Visit(held)
            .resolve(
                &original,
                &reference,
                at,
                |workspace, observation, check| {
                    check().map_err(|_| Error::ReviewUnavailable)?;
                    Ok((workspace, observation))
                },
            )
            .map_err(|_| Error::ReviewUnavailable)??;
        Ok(Self {
            original,
            reference,
            workspace,
            observation,
        })
    }

    pub(super) fn with_current<T>(
        &self,
        access: AssessmentAccess<'_>,
        at: i64,
        action: impl FnOnce(&dyn Fn() -> std::result::Result<(), Unavailable>) -> Result<T>,
    ) -> std::result::Result<Result<T>, Unavailable> {
        access.resolve(
            &self.original,
            &self.reference,
            at,
            |workspace, observation, check| {
                if workspace != self.workspace || observation != self.observation {
                    return Err(Error::StaleEvidence);
                }
                action(check)
            },
        )
    }
}

/// A first save already holds the original writer. Only Facts and Review
/// borrow a fresh passive owner. Neither kind of access escapes this call.
#[derive(Clone, Copy)]
pub(super) enum AssessmentAccess<'a> {
    Visit(&'a HeldSavedGoal<'a>),
    #[cfg(feature = "protected-employer-discovery")]
    Publication(
        &'a HeldSavedGoal<'a>,
        &'a crate::saved_goal_entries::HeldAssessmentPublication<'a>,
    ),
}

// The last source observation and the company page can expire at different
// times. Keep no positive answer if custody checks crossed a clock boundary.
pub(super) fn confirm_qualified_second(
    qualified: &std::cell::Cell<i64>,
    clock: impl Fn() -> i64,
    recheck: impl FnOnce(i64) -> std::result::Result<(), Unavailable>,
) -> std::result::Result<(), Unavailable> {
    let now = clock();
    if qualified.get() != now {
        recheck(now)?;
        if clock() != now {
            return Err(Unavailable);
        }
        qualified.set(now);
    }
    Ok(())
}

impl AssessmentAccess<'_> {
    fn resolve<T>(
        self,
        original: &supported::OriginalCampaign,
        reference: &str,
        at: i64,
        action: impl FnOnce(
            crate::store_file::Witness,
            crate::vacancy_assessment::official_observation::OfficialObservation,
            &dyn Fn() -> std::result::Result<(), Unavailable>,
        ) -> Result<T>,
    ) -> std::result::Result<Result<T>, Unavailable> {
        let held = match self {
            Self::Visit(held) => held,
            #[cfg(feature = "protected-employer-discovery")]
            Self::Publication(held, _) => held,
        };
        let read = |policy: Option<&dyn EmployerDecisions>,
                    current: &dyn Fn() -> std::result::Result<(), Unavailable>| {
            original.with_snapshot_checked(
                held.profile,
                held.original_profile,
                || {
                    held.check_current()?;
                    current()
                },
                |snapshot, check| {
                    Ok((|| {
                        let (db, workspace) = snapshot.ok_or(Error::StaleEvidence)?;
                        let Some(policy) = policy else {
                            let observation = super::assessment_observation(
                                db,
                                workspace,
                                &held.goal.id,
                                reference,
                                at,
                            )?;
                            return action(workspace, observation, check);
                        };
                        let discovery = Discovery {
                            owner: page_owner(held),
                            policy,
                        };
                        let groups = super::publication_groups(db)?;
                        let snapshot = super::project_groups(
                            &groups,
                            workspace,
                            held.goal.clone(),
                            at,
                            None,
                            Some(discovery),
                        )?;
                        let expected =
                            snapshot.discovery_binding.ok_or(Error::ReviewUnavailable)?;
                        let listing = snapshot
                            .listings
                            .into_iter()
                            .find(|row| row.opening.reference == reference)
                            .ok_or(Error::StaleEvidence)?;
                        // A former page seal cannot authorize a different tied
                        // publication. Re-evaluate the exact in-memory evidence
                        // when the clock changes, including at the final link.
                        let checked_at = std::cell::Cell::new(at);
                        let still_eligible = || {
                            check()?;
                            confirm_qualified_second(&checked_at, campaign::now, |now| {
                                let actual = discovery
                                    .qualify(held.goal, &groups, now)
                                    .map_err(|_| Unavailable)?;
                                if actual.binding != expected {
                                    return Err(Unavailable);
                                }
                                check()
                            })
                        };
                        still_eligible().map_err(|_| Error::ReviewUnavailable)?;
                        let outcome = action(workspace, listing.observation, &still_eligible);
                        still_eligible().map_err(|_| Error::ReviewUnavailable)?;
                        outcome
                    })())
                },
            )
        };
        #[cfg(feature = "protected-employer-discovery")]
        match self {
            Self::Visit(_) => {
                held.with_current_employer_decisions(|policy, check| read(Some(policy), check))
            }
            Self::Publication(_, grant) => {
                grant.with_decisions(|policy, check| read(Some(policy), check))
            }
        }
        #[cfg(not(feature = "protected-employer-discovery"))]
        read(None, &|| Ok(()))
    }
}

/// Retain the exact typed request, physical Campaign witness and computed value
/// until the same protected entry has been admitted again for release.
pub(crate) struct ComputedPublicRead {
    original: supported::OriginalCampaign,
    request: Read,
    outcome: ResolvedRead,
}

impl ComputedPublicRead {
    fn compute(held: &HeldSavedGoal<'_>, request: Read) -> std::result::Result<Self, Unavailable> {
        if !held.assessment_history_allowed
            && !matches!(&request, Read::Search(_) | Read::Preview(_))
        {
            return Err(Unavailable);
        }
        let (original, outcome) = with_discovery(held, &request, |policy| {
            let original = supported::OriginalCampaign::pin(held)?;
            let outcome = original.read(held, &request, policy, None)?;
            Ok((original, outcome))
        })?;
        Ok(Self {
            original,
            request,
            outcome,
        })
    }

    pub(crate) fn release(
        self,
        held: &HeldSavedGoal<'_>,
    ) -> std::result::Result<PublicReadOutcome, Unavailable> {
        with_discovery(held, &self.request, |policy| {
            self.original
                .read(held, &self.request, policy, Some(&self.outcome))
                .map(|read| read.outcome)
        })
    }

    #[cfg(test)]
    pub(crate) fn compute_json(
        held: &HeldSavedGoal<'_>,
        request: serde_json::Value,
    ) -> std::result::Result<Self, Unavailable> {
        Self::compute(
            held,
            serde_json::from_value(request).map_err(|_| Unavailable)?,
        )
    }
}

#[cfg(test)]
pub(crate) fn public_read_fixture(profile: &std::path::Path) -> (Uuid, Vec<u8>) {
    let source = super::tests::goal(profile, "Synthetic producer goal must stay private");
    for posting in 1..=21 {
        add_public_read_fixture_opening(profile, source, posting);
    }
    (source, public_read_fixture_bytes(profile).unwrap())
}

#[cfg(test)]
pub(crate) fn add_public_read_fixture_opening(
    profile: &std::path::Path,
    source: Uuid,
    posting: u32,
) {
    use super::tests::{unverified_public_attempt, verify_public_fixture};
    let at = campaign::now();
    let input = unverified_public_attempt(profile, source, "public-reader-fixture", posting, at);
    tauri::async_runtime::block_on(verify_public_fixture(
        profile,
        input,
        at,
        false,
        "<h2>Requirements</h2><p>Verified public example.</p>",
    ))
    .unwrap();
}

#[cfg(test)]
pub(crate) fn public_read_fixture_bytes(profile: &std::path::Path) -> std::io::Result<Vec<u8>> {
    std::fs::read(profile.join(campaign::FILE))
}

pub(crate) fn read_error(purpose: ApplicantPurpose, failure: FeatureReadFailure) -> Error {
    match (purpose, failure) {
        (
            ApplicantPurpose::Feature(SavedGoalFeature::VerifiedOpenings),
            FeatureReadFailure::StaleParent,
        ) => Error::StaleParent,
        #[cfg(feature = "protected-employer-discovery")]
        (ApplicantPurpose::EmployerDiscovery, FeatureReadFailure::StaleParent) => {
            Error::StaleParent
        }
        _ => Error::ReviewUnavailable,
    }
}

pub(crate) fn complete_read(
    purpose: ApplicantPurpose,
    outcome: std::result::Result<PublicReadOutcome, FeatureReadFailure>,
) -> Result<String> {
    outcome
        .map_err(|failure| read_error(purpose, failure))?
        .into_wire()
}

pub(crate) async fn read(window: WebviewWindow, child: Uuid, request: Read) -> Result<Response> {
    let feature = SavedGoalFeature::VerifiedOpenings;
    let purpose = match &request {
        #[cfg(feature = "protected-employer-discovery")]
        Read::Search(_) | Read::Preview(_) => ApplicantPurpose::EmployerDiscovery,
        #[cfg(not(feature = "protected-employer-discovery"))]
        Read::Search(_) | Read::Preview(_) => ApplicantPurpose::Feature(feature),
        Read::History { .. } | Read::Check { .. } => ApplicantPurpose::AssessmentHistory,
    };
    let state = window
        .try_state::<Arc<Entries>>()
        .ok_or_else(|| read_error(purpose, FeatureReadFailure::StaleParent))?;
    let entries = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let pending = entries
            .compute_feature(&window, child, feature, purpose, |held| {
                ComputedPublicRead::compute(held, request)
            })
            .map_err(|failure| read_error(purpose, failure))?;
        complete_read(
            purpose,
            entries.release_feature(&window, feature, purpose, pending, |held, computed| {
                computed.release(held)
            }),
        )
        .map(Response::new)
    })
    .await
    .map_err(|_| Error::ReviewUnavailable)?
}

#[cfg(test)]
#[test]
fn the_older_of_two_official_observations_can_expire_during_publication() {
    use std::cell::Cell;
    for (company, opening) in [(0, 60), (60, 0)] {
        let clock = Cell::new(86_399);
        let qualified = Cell::new(86_398);
        let eligible = |now| {
            (super::positive_age(now, company) && super::positive_age(now, opening))
                .then_some(())
                .ok_or(Unavailable)
        };
        assert!(
            confirm_qualified_second(
                &qualified,
                || clock.get(),
                |now| {
                    eligible(now)?;
                    clock.set(now + 1);
                    Ok(())
                }
            )
            .is_err()
        );
        assert_eq!(qualified.get(), 86_398);
        assert!(confirm_qualified_second(&qualified, || clock.get(), eligible).is_err());
        clock.set(86_399);
        assert!(confirm_qualified_second(&qualified, || clock.get(), eligible).is_ok());
        assert_eq!(qualified.get(), 86_399);
        clock.set(-1);
        assert!(confirm_qualified_second(&qualified, || clock.get(), eligible).is_err());
    }
}

#[cfg(test)]
#[test]
fn public_read_refusal_preserves_the_existing_typed_wire_only_for_this_role() {
    let public = ApplicantPurpose::Feature(SavedGoalFeature::VerifiedOpenings);
    assert_eq!(
        serde_json::to_string(&read_error(public, FeatureReadFailure::StaleParent)).unwrap(),
        "\"stale_parent\""
    );
    assert_eq!(
        serde_json::to_string(&read_error(public, FeatureReadFailure::DomainUnavailable)).unwrap(),
        "\"review_unavailable\""
    );
    assert_eq!(
        read_error(
            ApplicantPurpose::AssessmentHistory,
            FeatureReadFailure::StaleParent
        ),
        Error::ReviewUnavailable
    );
}
