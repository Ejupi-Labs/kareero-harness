//! Release a passive verified opening only from this native child and its original Campaign snapshot.
use super::{PageOwner, Preview, Search, assessment, page_from_snapshot, preview_from_snapshot};
use crate::{
    campaign::{self, Error, Result},
    saved_goal_entries::{Entries, HeldSavedGoal, SavedGoalFeature, Unavailable},
};
use serde::Deserialize;
use std::sync::Arc;
use tauri::{Manager, WebviewWindow, ipc::Response};
use uuid::Uuid;

#[derive(Clone, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Read {
    Search(Search),
    Preview(Preview),
    Check {
        original: assessment::AssessInput,
    },
    History {
        continuation: Option<assessment::HistoryCursor>,
    },
}

fn project(
    held: &HeldSavedGoal<'_>,
    request: &Read,
    original: Option<(&rusqlite::Connection, crate::store_file::Witness)>,
) -> Result<String> {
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

#[cfg(target_os = "linux")]
mod supported {
    use super::*;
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
            Ok(Self { parent, main })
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

pub(crate) async fn read(window: WebviewWindow, child: Uuid, request: Read) -> Result<Response> {
    #[cfg(target_os = "linux")]
    {
        let state = window
            .try_state::<Arc<Entries>>()
            .ok_or(Error::ReviewUnavailable)?;
        let entries = Arc::clone(state.inner());
        let feature = SavedGoalFeature::VerifiedOpenings;
        tauri::async_runtime::spawn_blocking(move || {
            let pending = entries
                .compute_feature(&window, child, feature, |held| {
                    let original = supported::OriginalCampaign::pin(held)?;
                    let wire = original.read(held, &request, None)?;
                    Ok((original, wire))
                })
                .map_err(|_| Error::ReviewUnavailable)?;
            entries
                .release_feature(&window, feature, pending, |held, (original, wire)| {
                    original
                        .read(held, &request, Some(&wire))
                        .map(Response::new)
                })
                .map_err(|_| Error::ReviewUnavailable)
        })
        .await
        .map_err(|_| Error::ReviewUnavailable)?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (window, child, request);
        Err(Error::ReviewUnavailable)
    }
}

#[cfg(test)]
mod tests {
    use crate::campaign::GoalCampaignSearch;
    use serde_json::{Value, json};
    use uuid::Uuid;

    #[test]
    fn current_opening_search_and_preview_accept_only_the_typed_child_and_the_passive_query() {
        let child = Uuid::new_v4();
        let base = json!({"action":"current_verified_opening","entry":child,
            "request":{"action":"search","terms":"engineer","continuation":null}});
        assert!(serde_json::from_value::<GoalCampaignSearch>(base.clone()).is_ok());
        let mut preview = base.clone();
        preview["request"] = json!({"action":"preview","reference":"ab".repeat(32)});
        assert!(serde_json::from_value::<GoalCampaignSearch>(preview).is_ok());
        for key in [
            "goalId",
            "applicantId",
            "originGoalLabel",
            "parent",
            "feature",
        ] {
            let mut caller_owned = base.clone();
            caller_owned[key] = Value::String(child.to_string());
            assert!(serde_json::from_value::<GoalCampaignSearch>(caller_owned).is_err());
            let mut query_owned = base.clone();
            query_owned["request"][key] = Value::String(child.to_string());
            assert!(serde_json::from_value::<GoalCampaignSearch>(query_owned).is_err());
        }
    }
}
