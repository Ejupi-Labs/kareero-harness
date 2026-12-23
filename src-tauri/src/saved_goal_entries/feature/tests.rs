use super::*;
use crate::{goal_store::GoalStore, goals::CreateGoalInput, saved_goal_entries::Move};
use std::cell::Cell;
use std::os::unix::fs::MetadataExt;
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};

struct Fixture {
    _temp: tempfile::TempDir,
    caller: Caller,
    goal: Uuid,
    authority: FixtureApplicant,
}
struct FixtureApplicant {
    original: File,
    goal: Uuid,
    selection: Mutex<ApplicantSelection>,
    available: AtomicBool,
}
struct FixtureGuard<'a> {
    owner: &'a FixtureApplicant,
    selection: MutexGuard<'a, ApplicantSelection>,
}
impl HeldApplicantSelection for FixtureGuard<'_> {
    fn original_profile(&self) -> &File {
        &self.owner.original
    }
    fn selection(&self) -> Result<ApplicantSelection, Unavailable> {
        self.owner
            .available
            .load(Ordering::Acquire)
            .then_some(*self.selection)
            .ok_or(Unavailable)
    }
}
impl ApplicantAuthority for FixtureApplicant {
    fn hold(
        &self,
        _: &Path,
        goal: Uuid,
    ) -> Result<Box<dyn HeldApplicantSelection + '_>, Unavailable> {
        if goal != self.goal {
            return Err(Unavailable);
        }
        Ok(Box::new(FixtureGuard {
            owner: self,
            selection: self.selection.lock().map_err(|_| Unavailable)?,
        }))
    }
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let profile = temp.path().join("workspace");
        let goal = Uuid::new_v4();
        GoalStore::new(&profile)
            .create_goal(CreateGoalInput {
                id: goal.to_string(),
                title: "Local role".to_owned(),
                aim: None,
            })
            .unwrap();
        let authority = FixtureApplicant {
            original: File::open(&profile).unwrap(),
            goal,
            selection: Mutex::new(ApplicantSelection {
                applicant_id: Uuid::new_v4(),
                enrollment_generation: Uuid::new_v4(),
                selection_generation: Uuid::new_v4(),
            }),
            available: AtomicBool::new(true),
        };
        Self {
            _temp: temp,
            caller: Caller {
                window: "main".into(),
                profile,
            },
            goal,
            authority,
        }
    }
    fn open(&self, entries: &Entries, issuer: Option<&dyn ApplicantAuthority>) -> Uuid {
        let parent = entries.begin_open().unwrap();
        entries
            .accept_goal_with_applicant(&self.caller, parent, self.goal, issuer)
            .unwrap();
        parent
    }
}

#[test]
fn goal_and_person_agent_issue_only_their_typed_children_and_restore_a_fresh_matching_parent() {
    let f = Fixture::new();
    let entries = Entries::default();
    let db = f.caller.profile.join("goals.sqlite3");
    let bytes = std::fs::read(&db).unwrap();
    let direct = f.open(&entries, Some(&f.authority));
    let change = |parent, feature, returning| {
        entries.change_feature(&f.caller, parent, feature, returning, &f.authority)
    };
    let company = change(direct, SavedGoalFeature::FollowedCompanies, false).unwrap();
    assert!(change(company, SavedGoalFeature::VerifiedOpenings, true).is_err());
    assert!(change(company, SavedGoalFeature::VerifiedOpenings, false).is_err());
    entries
        .with_feature_for(
            &f.caller,
            company,
            SavedGoalFeature::FollowedCompanies,
            &f.authority,
            |held| {
                assert_eq!(held.parent, FeatureParent::SavedGoal);
                assert_eq!(held.parent_generation, direct);
                assert_eq!(held.child_generation, company);
                assert!(!held.window_instance.is_nil());
                assert_eq!(held.profile, f.caller.profile);
                assert_eq!(
                    held.original_profile.metadata().unwrap().ino(),
                    std::fs::metadata(held.profile).unwrap().ino()
                );
                assert_eq!(held.goal.id, f.goal.to_string());
                assert!(!held.applicant.applicant_id.is_nil());
                Ok(())
            },
        )
        .unwrap();
    assert!(
        entries
            .with_feature_for::<()>(
                &f.caller,
                company,
                SavedGoalFeature::VerifiedOpenings,
                &f.authority,
                |_| panic!("wrong feature ran")
            )
            .is_err()
    );
    let restored = change(company, SavedGoalFeature::FollowedCompanies, true).unwrap();
    assert_ne!(restored, direct);
    let openings = change(restored, SavedGoalFeature::VerifiedOpenings, false).unwrap();
    let goal = change(openings, SavedGoalFeature::VerifiedOpenings, true).unwrap();
    let agent = Uuid::parse_str(
        &entries
            .transition(&f.caller, goal, Move::OpenAgent, |root, id| {
                crate::goal_agent::original_person_session(root, &id.to_string())
                    .map(|_| ())
                    .map_err(|_| Unavailable)
            })
            .unwrap(),
    )
    .unwrap();
    assert!(change(agent, SavedGoalFeature::FollowedCompanies, false).is_err());
    let child = change(agent, SavedGoalFeature::VerifiedOpenings, false).unwrap();
    assert!(
        entries
            .transition(&f.caller, child, Move::OpenSearch, |_, _| Ok(()))
            .is_err()
    );
    entries
        .with_feature_for(
            &f.caller,
            child,
            SavedGoalFeature::VerifiedOpenings,
            &f.authority,
            |held| {
                assert_eq!(held.parent, FeatureParent::PersonAgent { session: agent });
                assert_eq!(held.parent_generation, agent);
                Ok(())
            },
        )
        .unwrap();
    let restored_agent = change(child, SavedGoalFeature::VerifiedOpenings, true).unwrap();
    assert_ne!(restored_agent, agent);
    assert!(
        matches!(entries.get(&f.caller,restored_agent).unwrap().route,Route::Agent { session } if session==agent)
    );
    entries.leave(&f.caller, restored_agent).unwrap();
    let new_goal = f.open(&entries, Some(&f.authority));
    assert_ne!(new_goal, goal);
    assert!(change(new_goal, SavedGoalFeature::FollowedCompanies, false).is_ok());
    assert_eq!(std::fs::read(db).unwrap(), bytes);
    assert_eq!(std::fs::read_dir(&f.caller.profile).unwrap().count(), 1);
}

#[test]
fn a_new_applicant_selection_a_foreign_profile_and_an_unbound_parent_cannot_issue_or_use_the_child()
{
    let f = Fixture::new();
    let entries = Entries::default();
    let feature = SavedGoalFeature::VerifiedOpenings;
    let unbound = f.open(&entries, None);
    assert!(
        entries
            .change_feature(&f.caller, unbound, feature, false, &f.authority)
            .is_err()
    );
    f.authority.available.store(false, Ordering::Release);
    let unavailable = f.open(&entries, Some(&f.authority));
    f.authority.available.store(true, Ordering::Release);
    assert!(
        entries
            .change_feature(&f.caller, unavailable, feature, false, &f.authority)
            .is_err()
    );
    let direct = f.open(&entries, Some(&f.authority));
    let child = entries
        .change_feature(&f.caller, direct, feature, false, &f.authority)
        .unwrap();
    let original = *f.authority.selection.lock().unwrap();
    let other = Fixture::new();
    let foreign = FixtureApplicant {
        original: other.authority.original.try_clone().unwrap(),
        goal: f.goal,
        selection: Mutex::new(original),
        available: AtomicBool::new(true),
    };
    assert!(
        entries
            .with_feature_for::<()>(&f.caller, child, feature, &foreign, |_| panic!(
                "foreign profile entered"
            ))
            .is_err()
    );
    let other_caller = Caller {
        window: "other".into(),
        ..f.caller.clone()
    };
    assert!(
        entries
            .with_feature_for::<()>(&other_caller, child, feature, &f.authority, |_| panic!(
                "wrong window entered"
            ))
            .is_err()
    );
    for selection in [
        ApplicantSelection {
            applicant_id: Uuid::new_v4(),
            ..original
        },
        ApplicantSelection {
            enrollment_generation: Uuid::new_v4(),
            ..original
        },
        ApplicantSelection {
            selection_generation: Uuid::new_v4(),
            ..original
        },
    ] {
        *f.authority.selection.lock().unwrap() = selection;
        assert!(
            entries
                .with_feature_for::<()>(&f.caller, child, feature, &f.authority, |_| panic!(
                    "new selection entered"
                ))
                .is_err()
        );
        assert!(
            entries
                .change_feature(&f.caller, child, feature, true, &f.authority)
                .is_err()
        );
    }
    let fresh = f.open(&entries, Some(&f.authority));
    assert!(
        entries
            .change_feature(&f.caller, fresh, feature, false, &f.authority)
            .is_ok()
    );
}

#[test]
fn an_original_worker_result_needs_the_same_child_selection_and_goal_at_reply_release() {
    let f = Fixture::new();
    let entries = Entries::default();
    let feature = SavedGoalFeature::FollowedCompanies;
    let parent = f.open(&entries, Some(&f.authority));
    let child = entries
        .change_feature(&f.caller, parent, feature, false, &f.authority)
        .unwrap();
    let compute = |child| {
        entries.compute_for(f.caller.clone(), child, feature, &f.authority, |held| {
            Ok(held.applicant)
        })
    };
    let pending = compute(child).unwrap();
    let preserved = compute(child).unwrap();
    assert!(
        entries
            .release_for::<_, ()>(
                &f.caller,
                SavedGoalFeature::VerifiedOpenings,
                pending,
                &f.authority,
                |_, _| panic!("wrong adapter received result")
            )
            .is_err()
    );
    let positive = compute(child).unwrap();
    entries
        .release_for(
            &f.caller,
            feature,
            positive,
            &f.authority,
            |current, computed| {
                assert_eq!(current.applicant, computed);
                Ok(())
            },
        )
        .unwrap();
    entries.leave(&f.caller, child).unwrap();
    let same_goal = f.open(&entries, Some(&f.authority));
    let successor = entries
        .change_feature(&f.caller, same_goal, feature, false, &f.authority)
        .unwrap();
    entries.leave(&f.caller, child).unwrap();
    assert!(
        entries
            .release_for::<_, ()>(&f.caller, feature, preserved, &f.authority, |_, _| panic!(
                "successor received original"
            ))
            .is_err()
    );
    let previous = compute(successor).unwrap();
    f.authority.selection.lock().unwrap().selection_generation = Uuid::new_v4();
    assert!(
        entries
            .release_for::<_, ()>(&f.caller, feature, previous, &f.authority, |_, _| panic!(
                "changed selection received result"
            ))
            .is_err()
    );
}

#[test]
fn feature_admission_stabilizes_navigation_and_selection_and_withholds_a_disputed_post_effect_reply()
 {
    let f = Fixture::new();
    let entries = Entries::default();
    let feature = SavedGoalFeature::VerifiedOpenings;
    let parent = f.open(&entries, Some(&f.authority));
    let child = entries
        .change_feature(&f.caller, parent, feature, false, &f.authority)
        .unwrap();
    let effects = Cell::new(0);
    let result = entries.with_feature_for(&f.caller, child, feature, &f.authority, |held| {
        assert!(matches!(
            f.authority.selection.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        ));
        assert!(matches!(
            entries.0.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        ));
        held.check_current()?;
        effects.set(effects.get() + 1);
        // Controlled loss of the issuer's external custody at the final validation.
        f.authority.available.store(false, Ordering::Release);
        assert!(held.check_current().is_err());
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(effects.get(), 1);
    assert!(
        entries
            .with_feature_for(&f.caller, child, feature, &f.authority, |_| {
                effects.set(effects.get() + 1);
                Ok(())
            })
            .is_err()
    );
    assert_eq!(effects.get(), 1);
}

#[test]
fn the_feature_can_recheck_the_original_goals_file_at_its_own_final_admission() {
    let f = Fixture::new();
    let entries = Entries::default();
    let feature = SavedGoalFeature::VerifiedOpenings;
    let parent = f.open(&entries, Some(&f.authority));
    let child = entries
        .change_feature(&f.caller, parent, feature, false, &f.authority)
        .unwrap();
    let goals = f.caller.profile.join("goals.sqlite3");
    let other = f._temp.path().join("another-goals.sqlite3");
    let original = std::fs::read(&goals).unwrap();
    std::fs::copy(&goals, &other).unwrap();
    assert_ne!(
        std::fs::metadata(&other).unwrap().ino(),
        std::fs::metadata(&goals).unwrap().ino()
    );
    let admitted = Cell::new(false);
    let result = entries.with_feature_for(&f.caller, child, feature, &f.authority, |held| {
        held.check_current()?;
        std::fs::rename(&other, &goals).unwrap();
        held.check_current()?;
        admitted.set(true);
        Ok(())
    });
    assert!(result.is_err());
    assert!(!admitted.get());
    assert_eq!(std::fs::read(goals).unwrap(), original);
}

#[test]
fn saved_material_navigation_keeps_the_original_goal_and_revokes_prior_handles() {
    use crate::saved_goal_entries::MaterialsStep;
    let f = Fixture::new();
    let entries = Entries::default();
    let direct = f.open(&entries, None);
    let step = |handle, movement| {
        Uuid::parse_str(&entries.move_materials(&f.caller, handle, movement).unwrap()).unwrap()
    };
    let history = step(direct, MaterialsStep::OpenHistory);
    assert!(entries.get(&f.caller, direct).is_err());
    assert!(entries.inspection_owner(&f.caller, f.goal).is_some());
    assert!(
        entries
            .move_materials(&f.caller, history, MaterialsStep::OpenDocuments)
            .is_err()
    );
    let direct = step(history, MaterialsStep::ReturnToGoal);
    let agent = Uuid::parse_str(
        &entries
            .transition(&f.caller, direct, Move::OpenAgent, |root, goal| {
                crate::goal_agent::original_person_session(root, &goal.to_string())
                    .map(|_| ())
                    .map_err(|_| Unavailable)
            })
            .unwrap(),
    )
    .unwrap();
    assert!(entries.inspection_owner(&f.caller, f.goal).is_none());
    let discovery = step(agent, MaterialsStep::OpenDiscovery);
    assert!(entries.inspection_owner(&f.caller, f.goal).is_none());
    let documents = step(discovery, MaterialsStep::OpenDocuments);
    let owner = entries.inspection_owner(&f.caller, f.goal).unwrap();
    assert!(owner.current(&entries));
    let discovery = step(documents, MaterialsStep::ReturnToDiscovery);
    assert!(!owner.current(&entries));
    let documents = step(discovery, MaterialsStep::OpenDocuments);
    let history = step(documents, MaterialsStep::OpenHistory);
    let direct = step(history, MaterialsStep::ReturnToGoal);
    let wrong = Caller {
        window: "other".into(),
        profile: f.caller.profile.clone(),
    };
    assert!(
        entries
            .move_materials(&wrong, direct, MaterialsStep::OpenHistory)
            .is_err()
    );
    entries.teardown("main");
    assert!(
        entries
            .move_materials(&f.caller, direct, MaterialsStep::OpenHistory)
            .is_err()
    );
}

#[test]
fn one_current_materials_step_never_accepts_an_extra_navigation_request() {
    use crate::saved_goal_entries::{MaterialsStep, materials_step};
    use serde_json::json;
    use tauri::ipc::InvokeBody;

    let handle = Uuid::new_v4();
    let input = json!({"entry":handle, "step":"open_history"});
    let read = |value| materials_step(&InvokeBody::Json(value));
    let (actual, step) = read(json!({"input":input})).unwrap();
    assert_eq!(actual, handle);
    assert!(matches!(step, MaterialsStep::OpenHistory));
    for malformed in [
        json!({"input":input, "step":"open_documents"}),
        json!({"input":{"entry":handle,"step":"open_history","goalId":Uuid::new_v4()}}),
        json!({"input":{"entry":handle,"step":"open_settings"}}),
        json!({"input":{"entry":handle.simple().to_string(),"step":"open_history"}}),
        json!({"input":{"entry":Uuid::nil(),"step":"open_history"}}),
        json!({"input":[handle,"open_history"]}),
        json!({"input":null}),
        input,
    ] {
        assert!(read(malformed).is_err());
    }
    assert!(materials_step(&InvokeBody::Raw(vec![])).is_err());
}
