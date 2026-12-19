//! Release a passive verified opening only from this native child and its original Campaign snapshot.
use super::super::public_opening_request::Read;
use super::{PageOwner, assessment, page_from_snapshot, preview_from_snapshot};
use crate::{
    campaign::{self, Error, Result},
    saved_goal_entries::{
        ApplicantPurpose, Entries, FeatureReadFailure, HeldSavedGoal, SavedGoalFeature, Unavailable,
    },
};
use std::sync::Arc;
use tauri::{Manager, WebviewWindow, ipc::Response};
use uuid::Uuid;

fn project(
    held: &HeldSavedGoal<'_>,
    request: &Read,
    original: Option<(&rusqlite::Connection, crate::store_file::Witness)>,
) -> Result<String> {
    if !held.assessment_history_allowed
        && (!matches!(request, Read::Search(_) | Read::Preview(_)) || original.is_none())
    {
        return Err(Error::ReviewUnavailable);
    }
    let owner = PageOwner {
        child: held.child_generation,
        parent_generation: held.parent_generation,
        applicant: held.applicant.applicant_id,
        enrollment_generation: held.applicant.enrollment_generation,
        selection_generation: held.applicant.selection_generation,
    };
    let source = || {
        original
            .map(|(db, witness)| {
                // Only this destination is held. Another goal's private label has its own read authority.
                super::project_snapshot(db, witness, held.goal.clone(), campaign::now(), None)
            })
            .transpose()
    };
    match request {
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
    .map_err(|_| Error::StoreUnavailable)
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
            expected: Option<&str>,
        ) -> std::result::Result<String, Unavailable> {
            self.with_snapshot(
                held.profile,
                held.original_profile,
                || held.check_current(),
                |original| {
                    let wire = project(held, request, original).map_err(|_| Unavailable)?;
                    if expected.is_some_and(|previous| previous != wire) {
                        return Err(Unavailable);
                    }
                    Ok(wire)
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
                let wire = project(None)?;
                current()?;
                if !absent(original_profile) {
                    return Err(Unavailable);
                }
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
                    let wire = project(Some((db, witness)))?;
                    verify().map_err(|_| Unavailable)?;
                    current()?;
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

/// Retain the exact typed request, physical Campaign witness and computed value
/// until the same protected entry has been admitted again for release.
pub(crate) struct ComputedPublicRead {
    original: supported::OriginalCampaign,
    request: Read,
    wire: String,
}

impl ComputedPublicRead {
    fn compute(held: &HeldSavedGoal<'_>, request: Read) -> std::result::Result<Self, Unavailable> {
        if !held.assessment_history_allowed
            && !matches!(&request, Read::Search(_) | Read::Preview(_))
        {
            return Err(Unavailable);
        }
        let original = supported::OriginalCampaign::pin(held)?;
        let wire = original.read(held, &request, None)?;
        Ok(Self {
            original,
            request,
            wire,
        })
    }

    pub(crate) fn release(
        self,
        held: &HeldSavedGoal<'_>,
    ) -> std::result::Result<String, Unavailable> {
        self.original.read(held, &self.request, Some(&self.wire))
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
pub(crate) fn public_read_fixture(profile: &std::path::Path) -> Vec<u8> {
    use super::tests::{goal, unverified_public_attempt, verify_public_fixture};
    let source = goal(profile, "Synthetic producer goal must stay private");
    let at = campaign::now();
    let input = unverified_public_attempt(profile, source, "public-reader-fixture", 42, at);
    tauri::async_runtime::block_on(verify_public_fixture(
        profile,
        input,
        at,
        false,
        "<h2>Requirements</h2><p>Verified public example.</p>",
    ))
    .unwrap();
    public_read_fixture_bytes(profile).unwrap()
}

#[cfg(test)]
pub(crate) fn public_read_fixture_bytes(profile: &std::path::Path) -> std::io::Result<Vec<u8>> {
    std::fs::read(profile.join(campaign::FILE))
}

fn read_error(purpose: ApplicantPurpose, failure: FeatureReadFailure) -> Error {
    match (purpose, failure) {
        (
            ApplicantPurpose::Feature(SavedGoalFeature::VerifiedOpenings),
            FeatureReadFailure::StaleParent,
        ) => Error::StaleParent,
        _ => Error::ReviewUnavailable,
    }
}

pub(crate) async fn read(window: WebviewWindow, child: Uuid, request: Read) -> Result<Response> {
    let feature = SavedGoalFeature::VerifiedOpenings;
    let purpose = match &request {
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
        entries
            .release_feature(&window, feature, purpose, pending, |held, computed| {
                computed.release(held).map(Response::new)
            })
            .map_err(|failure| read_error(purpose, failure))
    })
    .await
    .map_err(|_| Error::ReviewUnavailable)?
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
