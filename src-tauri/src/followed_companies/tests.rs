use std::{fs, path::Path, sync::mpsc, thread, time::Duration};

use serde::Deserialize;
use uuid::Uuid;

use super::{
    EntryHeld, FollowedCompanyAuthority, FollowedCompanyEntry, FollowedCompanyParent,
    PersonGoalRoute,
};
use crate::{
    goal_store::GoalStore,
    goals::{CreateGoalInput, ErrorCode},
};

const FIXTURE: &str =
    include_str!("../../../tests/followed-companies/followed-company-fixture.json");

#[derive(Deserialize)]
struct Fixture {
    workspaces: Workspaces,
}

#[derive(Deserialize)]
struct Workspaces {
    primary: Workspace,
    foreign: Workspace,
}

#[derive(Deserialize)]
struct Workspace {
    identity: String,
    goals: Goals,
}

#[derive(Deserialize)]
struct Goals {
    rail: GoalSeed,
    operations: GoalSeed,
}

#[derive(Deserialize)]
struct GoalSeed {
    id: String,
    title: String,
}

fn fixture() -> Fixture {
    serde_json::from_str(FIXTURE).expect("read the shared fixture")
}

fn seed_goals(root: &Path, goals: &Goals) -> GoalStore {
    let store = GoalStore::new(root);
    for seed in [&goals.rail, &goals.operations] {
        let saved = store
            .create_goal(CreateGoalInput {
                id: seed.id.clone(),
                title: seed.title.clone(),
                aim: None,
            })
            .expect("seed the disposable workspace through the native goal store");
        assert_eq!(saved.id, seed.id);
        assert_eq!(saved.title, seed.title);
    }
    store
}

#[test]
fn same_saved_goal_id_does_not_identify_its_fixture_workspace() {
    let fixture = fixture();
    let Workspaces { primary, foreign } = fixture.workspaces;
    assert_ne!(primary.identity, foreign.identity);

    let isolated = tempfile::tempdir().expect("create isolated fixture parent");
    let primary_root = isolated.path().join("primary");
    let foreign_root = isolated.path().join("foreign");
    let primary_store = seed_goals(&primary_root, &primary.goals);
    let foreign_store = seed_goals(&foreign_root, &foreign.goals);
    let primary_path = primary_root.join("goals.sqlite3");
    let foreign_path = foreign_root.join("goals.sqlite3");
    let primary_before = fs::read(&primary_path).expect("read the original primary goal store");
    let foreign_before = fs::read(&foreign_path).expect("read the original foreign goal store");

    let shared_id = &primary.goals.rail.id;
    let primary_rail = primary_store.get_existing_goal(shared_id).unwrap();
    let foreign_rail = foreign_store.get_existing_goal(shared_id).unwrap();
    assert_eq!(primary_rail.id, foreign_rail.id);
    assert_eq!(primary_rail.title, foreign_rail.title);

    let primary_ops = primary_store
        .get_existing_goal(&primary.goals.operations.id)
        .unwrap();
    let foreign_ops = foreign_store
        .get_existing_goal(&foreign.goals.operations.id)
        .unwrap();
    assert_eq!(primary_ops.title, foreign_ops.title);
    assert_ne!(primary_ops.id, foreign_ops.id);
    let crossed = foreign_store
        .get_existing_goal(&primary_ops.id)
        .expect_err("the other workspace's exact operations goal is absent");
    assert_eq!(crossed.code, ErrorCode::GoalNotFound);
    assert_eq!(fs::read(primary_path).unwrap(), primary_before);
    assert_eq!(fs::read(foreign_path).unwrap(), foreign_before);
}

#[test]
fn passive_saved_goal_lookup_leaves_the_missing_workspace_absent() {
    let fixture = fixture();
    let isolated = tempfile::tempdir().expect("create isolated fixture parent");
    let missing = isolated.path().join("unopened-goal-workspace");
    let result = GoalStore::new(&missing)
        .get_existing_goal(&fixture.workspaces.primary.goals.rail.id)
        .expect_err("the goal store has never been initialized");
    assert_eq!(result.code, ErrorCode::GoalNotFound);
    assert!(!missing.exists());
}

#[derive(Default)]
struct ControlledAuthority(std::sync::Mutex<Option<FollowedCompanyParent>>);

impl ControlledAuthority {
    fn replace(&self, parent: Option<FollowedCompanyParent>) {
        *self.0.lock().unwrap() = parent;
    }
}

impl FollowedCompanyAuthority for ControlledAuthority {
    fn with_current<T>(
        &self,
        inspect: impl FnOnce(Option<&FollowedCompanyParent>) -> Result<T, EntryHeld>,
    ) -> Result<T, EntryHeld> {
        let current = self.0.lock().map_err(|_| EntryHeld)?;
        inspect(current.as_ref())
    }
}

fn saved_goal_parent(root: &Path, goal_id: &str) -> FollowedCompanyParent {
    FollowedCompanyParent {
        window_instance: Uuid::new_v4(),
        profile: root.to_owned(),
        applicant_generation: Uuid::new_v4(),
        navigation_generation: Uuid::new_v4(),
        goal_id: goal_id.to_owned(),
        route: PersonGoalRoute::SavedGoal,
    }
}

fn read_title(
    entry: &FollowedCompanyEntry,
    authority: &ControlledAuthority,
) -> Result<String, EntryHeld> {
    entry.read(Some(authority), |goal| goal.title.clone(), |title| title)
}

#[test]
fn missing_authority_or_exact_goal_keeps_the_entry_held_before_initialization() {
    let fixture = fixture();
    let isolated = tempfile::tempdir().expect("create isolated fixture parent");
    let missing = isolated.path().join("unopened-goal-workspace");
    let authority = ControlledAuthority::default();

    assert!(matches!(
        FollowedCompanyEntry::open(None::<&ControlledAuthority>),
        Err(EntryHeld)
    ));
    assert!(matches!(
        FollowedCompanyEntry::open(Some(&authority)),
        Err(EntryHeld)
    ));
    authority.replace(Some(saved_goal_parent(
        &missing,
        &fixture.workspaces.primary.goals.rail.id,
    )));
    assert!(matches!(
        FollowedCompanyEntry::open(Some(&authority)),
        Err(EntryHeld)
    ));
    assert!(!missing.exists());

    let saved = isolated.path().join("saved");
    seed_goals(&saved, &fixture.workspaces.primary.goals);
    let goal_path = saved.join("goals.sqlite3");
    let before = fs::read(&goal_path).unwrap();
    authority.replace(Some(saved_goal_parent(
        &saved,
        &fixture.workspaces.foreign.goals.operations.id,
    )));
    assert!(matches!(
        FollowedCompanyEntry::open(Some(&authority)),
        Err(EntryHeld)
    ));
    assert_eq!(fs::read(goal_path).unwrap(), before);
}

#[test]
fn a_direct_child_and_person_agent_child_follow_their_own_current_native_parent() {
    let fixture = fixture();
    let root = tempfile::tempdir().expect("create isolated fixture root");
    let goals = &fixture.workspaces.primary.goals;
    seed_goals(root.path(), goals);
    let path = root.path().join("goals.sqlite3");
    let before = fs::read(&path).unwrap();

    let authority = ControlledAuthority::default();
    let direct = saved_goal_parent(root.path(), &goals.rail.id);
    authority.replace(Some(direct.clone()));
    let direct_entry = FollowedCompanyEntry::open(Some(&authority)).unwrap();
    assert_eq!(
        read_title(&direct_entry, &authority).unwrap(),
        goals.rail.title
    );

    let agent = FollowedCompanyParent {
        navigation_generation: Uuid::new_v4(),
        route: PersonGoalRoute::AgentChild {
            parent_session: Uuid::new_v4(),
        },
        ..direct
    };
    authority.replace(Some(agent.clone()));
    assert_eq!(read_title(&direct_entry, &authority), Err(EntryHeld));
    let agent_entry = FollowedCompanyEntry::open(Some(&authority)).unwrap();
    assert_eq!(
        read_title(&agent_entry, &authority).unwrap(),
        goals.rail.title
    );

    authority.replace(Some(FollowedCompanyParent {
        route: PersonGoalRoute::AgentChild {
            parent_session: Uuid::new_v4(),
        },
        ..agent
    }));
    assert_eq!(read_title(&agent_entry, &authority), Err(EntryHeld));
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn current_goal_name_and_id_do_not_authorize_another_window_profile_or_applicant() {
    let fixture = fixture();
    let root = tempfile::tempdir().expect("create isolated fixture root");
    let primary_root = root.path().join("primary");
    let foreign_root = root.path().join("foreign");
    let primary = &fixture.workspaces.primary.goals;
    seed_goals(&primary_root, primary);
    seed_goals(&foreign_root, &fixture.workspaces.foreign.goals);

    let authority = ControlledAuthority::default();
    let original = saved_goal_parent(&primary_root, &primary.rail.id);
    authority.replace(Some(original.clone()));
    let entry = FollowedCompanyEntry::open(Some(&authority)).unwrap();

    let mismatched = [
        FollowedCompanyParent {
            window_instance: Uuid::new_v4(),
            ..original.clone()
        },
        FollowedCompanyParent {
            profile: foreign_root,
            ..original.clone()
        },
        FollowedCompanyParent {
            applicant_generation: Uuid::new_v4(),
            ..original.clone()
        },
        FollowedCompanyParent {
            goal_id: primary.operations.id.clone(),
            ..original.clone()
        },
        FollowedCompanyParent {
            navigation_generation: Uuid::new_v4(),
            ..original
        },
    ];
    for parent in mismatched {
        authority.replace(Some(parent));
        assert_eq!(
            entry.read::<(), ()>(
                Some(&authority),
                |_| panic!("mismatched authority must not compute the old scoped result"),
                |()| panic!("mismatched authority must not disclose a result"),
            ),
            Err(EntryHeld)
        );
    }
    authority.replace(None);
    assert_eq!(read_title(&entry, &authority), Err(EntryHeld));
}

#[test]
fn withdrawal_and_same_goal_reentry_suppress_the_delayed_original_reply() {
    let fixture = fixture();
    let root = tempfile::tempdir().expect("create isolated fixture root");
    let goals = &fixture.workspaces.primary.goals;
    seed_goals(root.path(), goals);
    let store_path = root.path().join("goals.sqlite3");
    let before = fs::read(&store_path).unwrap();
    let authority = ControlledAuthority::default();
    let parent = saved_goal_parent(root.path(), &goals.rail.id);
    authority.replace(Some(parent.clone()));
    let old_entry = FollowedCompanyEntry::open(Some(&authority)).unwrap();

    let (observed, snapshot_ready) = mpsc::channel();
    let (resume, permit_return) = mpsc::channel();
    thread::scope(|scope| {
        let entered = &old_entry;
        let current = &authority;
        let pending = scope.spawn(move || {
            entered.read::<String, ()>(
                Some(current),
                |goal| {
                    observed.send(()).unwrap();
                    permit_return.recv_timeout(Duration::from_secs(5)).unwrap();
                    goal.title.clone()
                },
                |_| panic!("the late original cannot construct a reply"),
            )
        });
        snapshot_ready.recv_timeout(Duration::from_secs(5)).unwrap();
        authority.replace(None);
        old_entry.withdraw().unwrap();
        authority.replace(Some(FollowedCompanyParent {
            navigation_generation: Uuid::new_v4(),
            ..parent
        }));
        let replacement = FollowedCompanyEntry::open(Some(&authority)).unwrap();
        resume.send(()).unwrap();
        assert_eq!(pending.join().unwrap(), Err(EntryHeld));
        old_entry.withdraw().unwrap();
        assert_eq!(
            read_title(&replacement, &authority).unwrap(),
            goals.rail.title
        );
    });

    assert_eq!(fs::read(store_path).unwrap(), before);
}

#[test]
fn explicit_child_withdrawal_prevents_release_even_when_the_ordinary_parent_is_current() {
    let fixture = fixture();
    let root = tempfile::tempdir().expect("create isolated fixture root");
    let goals = &fixture.workspaces.primary.goals;
    seed_goals(root.path(), goals);
    let authority = ControlledAuthority::default();
    authority.replace(Some(saved_goal_parent(root.path(), &goals.rail.id)));
    let entry = FollowedCompanyEntry::open(Some(&authority)).unwrap();

    let ready = entry
        .read(
            Some(&authority),
            |goal| goal.title.clone(),
            |title| {
                assert!(matches!(
                    authority.0.try_lock(),
                    Err(std::sync::TryLockError::WouldBlock)
                ));
                assert!(matches!(
                    entry.withdrawn.try_lock(),
                    Err(std::sync::TryLockError::WouldBlock)
                ));
                title
            },
        )
        .unwrap();
    assert_eq!(ready, goals.rail.title);
    assert_eq!(
        entry.read::<(), ()>(
            None::<&ControlledAuthority>,
            |_| panic!("missing authority cannot compute the scoped result"),
            |()| panic!("missing authority cannot construct a reply"),
        ),
        Err(EntryHeld)
    );
    assert_eq!(
        entry.read::<String, ()>(
            Some(&authority),
            |goal| {
                entry.withdraw().unwrap();
                goal.title.clone()
            },
            |_| panic!("the withdrawn child cannot construct a reply"),
        ),
        Err(EntryHeld)
    );
    let replacement = FollowedCompanyEntry::open(Some(&authority)).unwrap();
    assert_eq!(
        read_title(&replacement, &authority).unwrap(),
        goals.rail.title
    );
}

#[cfg(unix)]
#[test]
fn same_byte_substitute_goal_store_is_held_before_releasing_a_computed_reply() {
    let fixture = fixture();
    let root = tempfile::tempdir().expect("create isolated fixture root");
    let goals = &fixture.workspaces.primary.goals;
    seed_goals(root.path(), goals);
    let authority = ControlledAuthority::default();
    authority.replace(Some(saved_goal_parent(root.path(), &goals.rail.id)));
    let entry = FollowedCompanyEntry::open(Some(&authority)).unwrap();
    let goal_path = root.path().join("goals.sqlite3");
    let saved_path = root.path().join("original-goals.sqlite3");
    let before = fs::read(&goal_path).unwrap();

    assert_eq!(
        entry.read::<String, ()>(
            Some(&authority),
            |goal| {
                fs::rename(&goal_path, &saved_path).unwrap();
                fs::copy(&saved_path, &goal_path).unwrap();
                goal.title.clone()
            },
            |_| panic!("the late read cannot release from a substitute goal store"),
        ),
        Err(EntryHeld)
    );
    assert_eq!(fs::read(&saved_path).unwrap(), before);
    assert_eq!(fs::read(&goal_path).unwrap(), before);

    fs::rename(saved_path, &goal_path).unwrap();
    assert_eq!(read_title(&entry, &authority).unwrap(), goals.rail.title);
    assert_eq!(fs::read(goal_path).unwrap(), before);
}

#[test]
fn the_exact_saved_goal_is_checked_again_after_computation() {
    let fixture = fixture();
    let root = tempfile::tempdir().expect("create isolated fixture root");
    let goals = &fixture.workspaces.primary.goals;
    let store = seed_goals(root.path(), goals);
    let authority = ControlledAuthority::default();
    authority.replace(Some(saved_goal_parent(root.path(), &goals.rail.id)));
    let entry = FollowedCompanyEntry::open(Some(&authority)).unwrap();

    let result = entry.read::<String, ()>(
        Some(&authority),
        |goal| {
            assert_eq!(goal.id, goals.rail.id);
            let connection = store.connection().unwrap();
            assert_eq!(
                connection
                    .execute("DELETE FROM goals WHERE id = ?1", [&goal.id])
                    .unwrap(),
                1
            );
            goal.title.clone()
        },
        |_| panic!("the removed goal cannot construct a reply"),
    );
    assert_eq!(result, Err(EntryHeld));
    assert_eq!(
        store.get_existing_goal(&goals.operations.id).unwrap().title,
        goals.operations.title
    );
}
