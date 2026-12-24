//! Hold the original app profile and goals database across an in-process entry.
//! The existing scoped reader owns the actual SQLite handle and read transaction.
use super::Unavailable;
use crate::goals::Goal;
use std::path::Path;

#[cfg(target_os = "linux")]
mod supported {
    use super::*;
    use private_sqlite::{PrivateStore, read_snapshot_with_held_witness};
    use std::{
        fs::{File, OpenOptions},
        os::{fd::AsFd, unix::fs::OpenOptionsExt},
        path::PathBuf,
    };

    pub(super) struct Handles {
        parent_path: PathBuf,
        directory_name: String,
        parent: File,
        directory: File,
        goals: File,
    }
    impl Handles {
        pub(super) fn open(profile: &Path) -> Result<Self, Unavailable> {
            let parent_path = profile.parent().ok_or(Unavailable)?.to_owned();
            let directory_name = profile
                .file_name()
                .and_then(|v| v.to_str())
                .ok_or(Unavailable)?
                .to_owned();
            let open = |path: &Path, flags| {
                OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_PATH | libc::O_NOFOLLOW | flags)
                    .open(path)
                    .map_err(|_| Unavailable)
            };
            Ok(Self {
                parent: open(&parent_path, libc::O_DIRECTORY)?,
                directory: open(profile, libc::O_DIRECTORY)?,
                goals: open(&profile.join("goals.sqlite3"), 0)?,
                parent_path,
                directory_name,
            })
        }
        pub(super) fn observe_continuity(
            &self,
        ) -> Result<
            crate::applicant_enrollment_bootstrap::linux::anchor::OriginalContinuity,
            Unavailable,
        > {
            use crate::applicant_enrollment_bootstrap::linux::anchor::OriginalContinuity;
            let continuity = OriginalContinuity::new().map_err(|_| Unavailable)?;
            for original in [&self.parent, &self.directory, &self.goals] {
                continuity
                    .observe(original, false)
                    .map_err(|_| Unavailable)?;
            }
            Ok(continuity)
        }

        pub(super) fn matches_profile(&self, held: &File) -> Result<(), Unavailable> {
            use std::os::unix::fs::MetadataExt;
            let original = self.directory.metadata().map_err(|_| Unavailable)?;
            let supplied = held.metadata().map_err(|_| Unavailable)?;
            if supplied.is_dir()
                && original.dev() == supplied.dev()
                && original.ino() == supplied.ino()
            {
                Ok(())
            } else {
                Err(Unavailable)
            }
        }
        pub(crate) fn read<T>(
            &self,
            id: &str,
            current: impl FnMut() -> bool,
            action: impl FnOnce(
                Goal,
                &dyn Fn() -> Result<(), Unavailable>,
                &dyn Fn() -> Result<(), Unavailable>,
            ) -> Result<T, Unavailable>,
        ) -> Result<T, Unavailable> {
            let source = PrivateStore {
                root_path: &self.parent_path,
                root: self.parent.as_fd(),
                directory_name: &self.directory_name,
                directory: self.directory.as_fd(),
                leaf_name: "goals.sqlite3",
                leaf: self.goals.as_fd(),
            };
            read_snapshot_with_held_witness(source, current, |db, check_file, held_file| {
                let version: i64 = db
                    .pragma_query_value(None, "user_version", |r| r.get(0))
                    .map_err(|_| Unavailable)?;
                if version != 1 {
                    return Err(Unavailable);
                }
                let exact: bool = db.query_row("SELECT (SELECT count(*) FROM sqlite_schema)=2
                    AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='goals' AND sql=?1)
                    AND EXISTS(SELECT 1 FROM sqlite_schema WHERE type='index' AND name='sqlite_autoindex_goals_1' AND sql IS NULL)",
                    [crate::goal_store::SCHEMA], |row| row.get(0)).map_err(|_| Unavailable)?;
                if !exact {
                    return Err(Unavailable);
                }
                let goal = db
                    .query_row(
                        "SELECT id,title,aim,created_at FROM goals WHERE id=?1",
                        [id],
                        crate::goal_store::read_goal,
                    )
                    .map_err(|_| Unavailable)?;
                if goal.id != id {
                    return Err(Unavailable);
                }
                action(goal, &|| check_file().map_err(|_| Unavailable), &|| {
                    held_file().map_err(|_| Unavailable)
                })
            })
        }
    }
}

pub(crate) struct OriginalGoal {
    #[cfg(target_os = "linux")]
    source: supported::Handles,
    pub(crate) id: uuid::Uuid,
}
impl OriginalGoal {
    #[cfg(target_os = "linux")]
    pub(super) fn observe_continuity(
        &self,
    ) -> Result<crate::applicant_enrollment_bootstrap::linux::anchor::OriginalContinuity, Unavailable>
    {
        self.source.observe_continuity()
    }

    pub(super) fn open(profile: &Path, id: uuid::Uuid) -> Result<Self, Unavailable> {
        #[cfg(target_os = "linux")]
        {
            Ok(Self {
                source: supported::Handles::open(profile)?,
                id,
            })
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (profile, id);
            Err(Unavailable)
        }
    }
    pub(super) fn matches_profile(&self, file: &std::fs::File) -> Result<(), Unavailable> {
        #[cfg(target_os = "linux")]
        {
            self.source.matches_profile(file)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = file;
            Err(Unavailable)
        }
    }
    pub(crate) fn read<T>(
        &self,
        current: impl FnMut() -> bool,
        action: impl FnOnce(Goal) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.read_with_file_check(current, |goal, _| action(goal))
    }

    pub(super) fn read_with_file_check<T>(
        &self,
        current: impl FnMut() -> bool,
        action: impl FnOnce(Goal, &dyn Fn() -> Result<(), Unavailable>) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        self.read_with_held_witness(current, |goal, check, _| action(goal, check))
    }

    /// Keep a full connection check and a separate physical witness within the
    /// same goal read. The latter is callable during another store's pager.
    pub(super) fn read_with_held_witness<T>(
        &self,
        current: impl FnMut() -> bool,
        action: impl FnOnce(
            Goal,
            &dyn Fn() -> Result<(), Unavailable>,
            &dyn Fn() -> Result<(), Unavailable>,
        ) -> Result<T, Unavailable>,
    ) -> Result<T, Unavailable> {
        #[cfg(target_os = "linux")]
        {
            self.source.read(&self.id.to_string(), current, action)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (current, action);
            Err(Unavailable)
        }
    }
}
