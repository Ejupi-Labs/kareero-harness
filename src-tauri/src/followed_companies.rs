use std::{path::PathBuf, sync::Mutex};

use uuid::Uuid;

use crate::{goal_store::GoalStore, goals::Goal, store_file::StoreFile};

#[derive(Clone, Debug, Eq, PartialEq)]
enum PersonGoalRoute {
    SavedGoal,
    AgentChild { parent_session: Uuid },
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct FollowedCompanyParent {
    window_instance: Uuid,
    profile: PathBuf,
    applicant_generation: Uuid,
    navigation_generation: Uuid,
    goal_id: String,
    route: PersonGoalRoute,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct EntryHeld;

// The caller supplies the currently accepted native parent under its own
// authority guard. The child never creates or updates navigation generations.
trait FollowedCompanyAuthority {
    fn with_current<T>(
        &self,
        inspect: impl FnOnce(Option<&FollowedCompanyParent>) -> Result<T, EntryHeld>,
    ) -> Result<T, EntryHeld>;
}

struct FollowedCompanyEntry {
    parent: FollowedCompanyParent,
    goals_file: StoreFile,
    withdrawn: Mutex<bool>,
}

impl FollowedCompanyEntry {
    fn open(authority: Option<&impl FollowedCompanyAuthority>) -> Result<Self, EntryHeld> {
        // An ordinary entry without an applicant and navigation issuer is held
        // before any filesystem access.
        let authority = authority.ok_or(EntryHeld)?;
        authority.with_current(|current| {
            let parent = current.ok_or(EntryHeld)?;
            let goals_file =
                StoreFile::bind(&parent.profile, "goals.sqlite3", false).map_err(|_| EntryHeld)?;
            // This existing goal reader uses a non-initializing read snapshot.
            GoalStore::new(&parent.profile).with_draft_goal(
                &parent.goal_id,
                |_| {
                    goals_file.recheck().map_err(|_| EntryHeld)?;
                    Ok(Self {
                        parent: parent.clone(),
                        goals_file,
                        withdrawn: Mutex::new(false),
                    })
                },
                |_| EntryHeld,
            )
        })
    }

    fn withdraw(&self) -> Result<(), EntryHeld> {
        *self.withdrawn.lock().map_err(|_| EntryHeld)? = true;
        Ok(())
    }

    fn read<Computed, Reply>(
        &self,
        authority: Option<&impl FollowedCompanyAuthority>,
        compute: impl FnOnce(&Goal) -> Computed,
        build_reply: impl FnOnce(Computed) -> Reply,
    ) -> Result<Reply, EntryHeld> {
        let authority = authority.ok_or(EntryHeld)?;
        let original = self.with_current_goal(authority, Ok)?;
        let result = compute(&original);
        self.with_current_goal(authority, |current| {
            if current != original {
                return Err(EntryHeld);
            }
            // Build the reply under both guards. Deliver only the successful
            // result after the final original-file recheck.
            Ok(build_reply(result))
        })
    }

    fn with_current_goal<T>(
        &self,
        authority: &impl FollowedCompanyAuthority,
        use_goal: impl FnOnce(Goal) -> Result<T, EntryHeld>,
    ) -> Result<T, EntryHeld> {
        authority.with_current(|current| {
            if current != Some(&self.parent) {
                return Err(EntryHeld);
            }
            let withdrawn = self.withdrawn.lock().map_err(|_| EntryHeld)?;
            if *withdrawn {
                return Err(EntryHeld);
            }
            self.goals_file.recheck().map_err(|_| EntryHeld)?;
            GoalStore::new(&self.parent.profile).with_draft_goal(
                &self.parent.goal_id,
                |goal| {
                    self.goals_file.recheck().map_err(|_| EntryHeld)?;
                    let result = use_goal(goal)?;
                    self.goals_file.recheck().map_err(|_| EntryHeld)?;
                    Ok(result)
                },
                |_| EntryHeld,
            )
        })
    }
}

mod tests;
