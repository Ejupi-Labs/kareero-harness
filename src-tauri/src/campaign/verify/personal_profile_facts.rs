//! Read confirmed contributions only for the applicant who requested this assessment.
//! Keep the original file under observation between the offer, review, and decision.
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::OriginalContinuity,
    campaign::{Error, Result},
    profile_fact_store::confirmed_for_opening,
    profile_facts::ProfileFact,
    saved_goal_entries::{HeldSavedGoal, Unavailable},
};
use private_sqlite::{PrivateStore, read_snapshot_with_file_check};
use std::{
    fs::{File, OpenOptions},
    os::{
        fd::{AsFd, AsRawFd},
        unix::fs::OpenOptionsExt,
    },
    path::{Path, PathBuf},
};

const FILE: &str = "career-profile.sqlite3";

#[derive(Clone)]
pub(super) struct OriginalFacts(OriginalContinuity);

impl OriginalFacts {
    pub(super) fn current(&self) -> bool {
        self.0.current()
    }
}

pub(super) fn with_current<T>(
    held: &HeldSavedGoal<'_>,
    action: impl FnOnce(&[ProfileFact], &dyn Fn() -> Result<()>, OriginalFacts) -> Result<T>,
) -> Result<T> {
    if !held.assessment_facts_allowed {
        return Err(Error::ReviewUnavailable);
    }
    read(
        held.profile,
        held.original_profile,
        || held.check_current(),
        action,
    )
}

fn read<T>(
    profile: &Path,
    original: &File,
    current: impl Fn() -> std::result::Result<(), Unavailable>,
    action: impl FnOnce(&[ProfileFact], &dyn Fn() -> Result<()>, OriginalFacts) -> Result<T>,
) -> Result<T> {
    let unavailable = |_| Error::StoreUnavailable;
    current().map_err(unavailable)?;
    let parent_path = profile.parent().ok_or(Error::StoreUnavailable)?;
    let parent = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(parent_path)
        .map_err(|_| Error::StoreUnavailable)?;
    let watch = OriginalContinuity::new().map_err(|_| Error::StoreUnavailable)?;
    for directory in [&parent, original] {
        watch
            .observe(directory, false)
            .map_err(|_| Error::StoreUnavailable)?;
    }
    let path = PathBuf::from("/proc/self/fd")
        .join(original.as_raw_fd().to_string())
        .join(FILE);
    let main = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| Error::StoreUnavailable)?;
    let metadata = main.metadata().map_err(|_| Error::StoreUnavailable)?;
    if !metadata.is_file() || metadata.len() > 32 * 1024 * 1024 {
        return Err(Error::StoreUnavailable);
    }
    watch
        .observe_database(&main)
        .map_err(|_| Error::StoreUnavailable)?;
    let store = PrivateStore {
        root_path: parent_path,
        root: parent.as_fd(),
        directory_name: profile
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or(Error::StoreUnavailable)?,
        directory: original.as_fd(),
        leaf_name: FILE,
        leaf: main.as_fd(),
    };
    let live = || watch.current() && current().is_ok();
    // Failure on release can follow a successful publication in another store.
    // The caller must check that operation before considering another decision.
    let mut could_have_saved = false;
    let result: std::result::Result<Result<T>, Unavailable> =
        read_snapshot_with_file_check(store, live, |db, verify| {
            let facts = confirmed_for_opening(db).map_err(|_| Unavailable)?;
            let check = || {
                verify().map_err(|_| Error::StoreUnavailable)?;
                live().then_some(()).ok_or(Error::StaleEvidence)
            };
            check().map_err(|_| Unavailable)?;
            let outcome = action(&facts, &check, OriginalFacts(watch.clone()));
            could_have_saved =
                outcome.is_ok() || matches!(&outcome, Err(Error::WriteOutcomeUnknown));
            check().map_err(|_| Unavailable)?;
            Ok(outcome)
        });
    result.map_err(|_| {
        if could_have_saved {
            Error::WriteOutcomeUnknown
        } else {
            Error::StoreUnavailable
        }
    })?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{profile_fact_store::ProfileFactStore, profile_facts::ConfirmationInput};
    use std::{cell::Cell, fs};
    use uuid::Uuid;

    fn workspace() -> (tempfile::TempDir, PathBuf, File) {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("profile");
        fs::create_dir(&profile).unwrap();
        for path in [temp.path(), &profile] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let directory = File::open(&profile).unwrap();
        (temp, profile, directory)
    }

    fn contribution() -> ConfirmationInput {
        ConfirmationInput {
            request_id: Uuid::new_v4().to_string(),
            fact_id: None,
            expected_revision: None,
            kind: "project".into(),
            contribution: "Validated embedded software for four years.".into(),
            source: "Project review".into(),
        }
    }

    #[test]
    fn unavailable_profile_is_not_an_empty_choice_and_never_initialized() {
        let (_temp, path, original) = workspace();
        let result = read(
            &path,
            &original,
            || Ok(()),
            |_, _, _| -> Result<()> { panic!("a missing store reached personal selection") },
        );
        assert!(result.is_err());
        assert_eq!(fs::read_dir(&path).unwrap().count(), 0);
    }

    #[test]
    fn choices_match_the_current_profile_and_expire_after_an_edit() {
        let (_temp, path, original) = workspace();
        let store = ProfileFactStore::new(&path);
        store.confirm(contribution()).unwrap();
        store.confirm(contribution()).unwrap();
        let profile = store.list().unwrap();
        assert_eq!(profile.len(), 2);
        let before = fs::read(path.join(FILE)).unwrap();
        let continuity = read(
            &path,
            &original,
            || Ok(()),
            |choices, check, continuity| {
                assert_eq!(choices, profile);
                assert_ne!(choices[0].id, choices[1].id);
                check()?;
                Ok(continuity)
            },
        )
        .unwrap();
        assert_eq!(before, fs::read(path.join(FILE)).unwrap());
        assert!(continuity.current());
        assert_eq!(store.list().unwrap(), profile);
        assert!(
            continuity.current(),
            "rereading an unchanged profile lost the offered choices"
        );
        store
            .confirm(ConfirmationInput {
                fact_id: Some(profile[0].id.clone()),
                expected_revision: Some(profile[0].revision.clone()),
                contribution: "Validated embedded software for five years.".into(),
                ..contribution()
            })
            .unwrap();
        assert!(!continuity.current());
        let next = read(
            &path,
            &original,
            || Ok(()),
            |facts, _, _| Ok(facts.to_vec()),
        )
        .unwrap();
        assert_eq!(next, store.list().unwrap());
        assert_ne!(next, profile);
    }

    #[test]
    fn losing_the_original_or_the_entry_withholds_selected_evidence() {
        let (_temp, path, original) = workspace();
        ProfileFactStore::new(&path)
            .confirm(contribution())
            .unwrap();
        let active = Cell::new(true);
        assert!(
            read(
                &path,
                &original,
                || active.get().then_some(()).ok_or(Unavailable),
                |_, check, _| {
                    active.set(false);
                    assert!(check().is_err());
                    Ok(())
                }
            )
            .is_err()
        );

        let saved = path.join(FILE);
        let parked = path.join("original");
        let monitor = read(&path, &original, || Ok(()), |_, _, live| Ok(live)).unwrap();
        fs::rename(&saved, &parked).unwrap();
        fs::copy(&parked, &saved).unwrap();
        fs::rename(&parked, &saved).unwrap();
        assert!(!monitor.current());
    }

    #[test]
    fn a_rewritten_contribution_with_an_unchanged_receipt_is_not_evidence() {
        let (_temp, path, original) = workspace();
        ProfileFactStore::new(&path)
            .confirm(contribution())
            .unwrap();
        rusqlite::Connection::open(path.join(FILE))
            .unwrap()
            .execute(
                "UPDATE profile_facts SET contribution='A different project'",
                [],
            )
            .unwrap();
        let result = read(
            &path,
            &original,
            || Ok(()),
            |_, _, _| -> Result<()> { panic!("a corrupted profile reached selection") },
        );
        assert!(result.is_err());
    }
}
