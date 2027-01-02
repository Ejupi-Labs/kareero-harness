use super::*;
use crate::{goal_store::GoalStore, goals::CreateGoalInput, saved_goal_entries::Move};
use std::cell::Cell;
use std::os::unix::fs::MetadataExt;
use std::sync::{
    Mutex, MutexGuard,
    atomic::{AtomicBool, Ordering},
};

#[cfg(feature = "protected-employer-discovery")]
mod employer_discovery;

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
    fn permits(&self, _: ApplicantPurpose) -> bool {
        true
    }
    fn with_hold(
        &self,
        _: &Path,
        goal: Uuid,
        visit: &mut dyn FnMut(&dyn HeldApplicantSelection) -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable> {
        if goal != self.goal {
            return Err(Unavailable);
        }
        visit(&FixtureGuard {
            owner: self,
            selection: self.selection.lock().map_err(|_| Unavailable)?,
        })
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

struct AgentCapture<'a, F> {
    applicant: &'a FixtureApplicant,
    release: F,
}

impl<F: Fn() -> Result<(), Unavailable> + Send + Sync> ApplicantAuthority for AgentCapture<'_, F> {
    fn permits(&self, purpose: ApplicantPurpose) -> bool {
        purpose == ApplicantPurpose::Capture
    }

    fn retire_on_loss(&self) -> bool {
        true
    }

    fn with_hold(
        &self,
        profile: &Path,
        goal: Uuid,
        visit: &mut dyn FnMut(&dyn HeldApplicantSelection) -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable> {
        self.applicant.with_hold(profile, goal, visit)?;
        (self.release)()
    }
}

fn original_agent_session(
    root: &Path,
    goal: Uuid,
) -> Result<crate::goal_agent::PersonSession, Unavailable> {
    crate::goal_agent::original_person_session(root, &goal.to_string()).map_err(|_| Unavailable)
}

#[test]
fn a_bound_direct_agent_open_requires_the_original_applicant_before_reading() {
    let f = Fixture::new();
    let entries = Entries::default();
    let direct = f.open(&entries, Some(&f.authority));
    let issuer = AgentCapture {
        applicant: &f.authority,
        release: || Ok(()),
    };
    assert!(
        entries
            .open_person_agent(&f.caller, direct, None, |_, _| panic!(
                "unbound fallback ran"
            ))
            .is_err()
    );
    f.authority.available.store(false, Ordering::Release);
    assert!(
        entries
            .open_person_agent(&f.caller, direct, Some(&issuer), |_, _| panic!(
                "lost applicant reached Agent"
            ))
            .is_err()
    );
    let retained = entries.get(&f.caller, direct).unwrap();
    assert!(matches!(retained.route, Route::Direct));
    assert_eq!(retained.applicant, None);
}

#[test]
fn losing_the_applicant_during_the_agent_read_withholds_the_one_snapshot() {
    let f = Fixture::new();
    let entries = Entries::default();
    let direct = f.open(&entries, Some(&f.authority));
    let issuer = AgentCapture {
        applicant: &f.authority,
        release: || panic!("a lost applicant reached release"),
    };
    let reads = Cell::new(0);
    let result = entries.open_person_agent(&f.caller, direct, Some(&issuer), |root, goal| {
        reads.set(reads.get() + 1);
        let session = original_agent_session(root, goal)?;
        f.authority.available.store(false, Ordering::Release);
        Ok(session)
    });
    assert!(result.is_err());
    assert_eq!(reads.get(), 1);
    let retained = entries.get(&f.caller, direct).unwrap();
    assert!(matches!(retained.route, Route::Direct));
    assert_eq!(retained.applicant, None);
}

#[test]
fn failing_the_agent_release_retires_only_the_generation_it_issued() {
    for replacement in [false, true] {
        let f = Fixture::new();
        let entries = Entries::default();
        let direct = f.open(&entries, Some(&f.authority));
        let issued = Mutex::new(None);
        let successor = Mutex::new(None);
        let issuer = AgentCapture {
            applicant: &f.authority,
            release: || {
                let agent = entries.0.lock().unwrap().entry.as_ref().unwrap().handle;
                assert_ne!(agent, direct);
                assert!(matches!(entries.get(&f.caller, agent).unwrap().route,
                    Route::Agent { session } if session == agent));
                *issued.lock().unwrap() = Some(agent);
                f.authority.available.store(false, Ordering::Release);
                if replacement {
                    *successor.lock().unwrap() = Some(f.open(&entries, None));
                }
                Err(Unavailable)
            },
        };
        let reads = Cell::new(0);
        assert!(
            entries
                .open_person_agent(&f.caller, direct, Some(&issuer), |root, goal| {
                    reads.set(reads.get() + 1);
                    original_agent_session(root, goal)
                })
                .is_err()
        );
        assert_eq!(reads.get(), 1);
        assert!(entries.get(&f.caller, direct).is_err());
        assert!(
            entries
                .get(&f.caller, issued.into_inner().unwrap().unwrap())
                .is_err()
        );
        if let Some(newer) = successor.into_inner().unwrap() {
            assert!(matches!(
                entries.get(&f.caller, newer).unwrap().route,
                Route::Direct
            ));
        } else {
            assert!(entries.0.lock().unwrap().entry.is_none());
        }
    }
}

#[test]
fn the_original_agent_entry_reads_once_and_ordinary_navigation_does_not_need_capture() {
    let f = Fixture::new();
    let entries = Entries::default();
    let direct = f.open(&entries, Some(&f.authority));
    let released = AtomicBool::new(false);
    let issuer = AgentCapture {
        applicant: &f.authority,
        release: || {
            assert!(!released.swap(true, Ordering::AcqRel));
            Ok(())
        },
    };
    let reads = Cell::new(0);
    let (agent, snapshot) = entries
        .open_person_agent(&f.caller, direct, Some(&issuer), |root, goal| {
            reads.set(reads.get() + 1);
            original_agent_session(root, goal)
        })
        .unwrap();
    let agent = Uuid::parse_str(&agent).unwrap();
    assert_ne!(agent, direct);
    assert!(released.load(Ordering::Acquire));
    assert_eq!(reads.get(), 1);
    assert_eq!(snapshot.goal_id, f.goal.to_string());
    assert!(entries.get(&f.caller, direct).is_err());
    let opened = entries.get(&f.caller, agent).unwrap();
    assert!(opened.applicant.is_some());
    assert!(matches!(opened.route, Route::Agent { session } if session == agent));

    f.authority.available.store(false, Ordering::Release);
    let mut current = agent;
    for movement in [Move::OpenSearch, Move::LeaveAgentView] {
        let episode = Uuid::parse_str(
            &entries
                .transition(&f.caller, current, movement, |_, _| {
                    panic!("leaving Agent read a session")
                })
                .unwrap(),
        )
        .unwrap();
        let (resumed, snapshot) = entries
            .open_person_agent(&f.caller, episode, None, original_agent_session)
            .unwrap();
        let resumed = Uuid::parse_str(&resumed).unwrap();
        assert_eq!(snapshot.goal_id, f.goal.to_string());
        assert!(
            matches!(entries.get(&f.caller, resumed).unwrap().route, Route::Agent { session } if session == agent)
        );
        current = resumed;
    }
    entries.leave(&f.caller, current).unwrap();

    let unbound = f.open(&entries, None);
    let (ordinary, snapshot) = entries
        .open_person_agent(&f.caller, unbound, None, original_agent_session)
        .unwrap();
    let ordinary = Uuid::parse_str(&ordinary).unwrap();
    assert_eq!(snapshot.goal_id, f.goal.to_string());
    let opened = entries.get(&f.caller, ordinary).unwrap();
    assert_eq!(opened.applicant, None);
    assert!(matches!(opened.route, Route::Agent { session } if session == ordinary));
}

#[test]
fn a_general_applicant_visitor_cannot_supply_a_private_assessment_action() {
    let f = Fixture::new();
    let entries = Entries::default();
    let direct = f.open(&entries, Some(&f.authority));
    let feature = SavedGoalFeature::VerifiedOpenings;
    let child = entries
        .change_feature(&f.caller, direct, feature, false, &f.authority)
        .unwrap();
    // Even this permissive synthetic issuer only implements a plain selection.
    for purpose in [
        ApplicantPurpose::OpeningFacts,
        ApplicantPurpose::OpeningReview,
        ApplicantPurpose::OpeningCommit,
        ApplicantPurpose::OpeningHistory,
    ] {
        let called = Cell::new(false);
        let result = entries.with_feature_purpose_for(
            &f.caller,
            child,
            feature,
            purpose,
            &f.authority,
            |_| {
                called.set(true);
                Ok(())
            },
        );
        assert!(result.is_err());
        assert!(!called.get());
    }
    entries
        .with_feature_for(&f.caller, child, feature, &f.authority, |held| {
            assert!(held.assessment_root().is_err());
            Ok(())
        })
        .unwrap();
}

#[cfg(feature = "protected-employer-discovery")]
#[test]
fn a_general_applicant_visitor_cannot_supply_a_campaign_application_policy() {
    let f = Fixture::new();
    let entries = Entries::default();
    let parent = f.open(&entries, Some(&f.authority));
    let feature = SavedGoalFeature::VerifiedOpenings;
    let child = entries
        .change_feature(&f.caller, parent, feature, false, &f.authority)
        .unwrap();
    for handle in [parent, child] {
        assert!(
            entries
                .with_feature_purpose_for::<()>(
                    &f.caller,
                    handle,
                    feature,
                    ApplicantPurpose::CampaignApplication,
                    &f.authority,
                    |_| panic!("a selection without an application grant reached the visitor"),
                )
                .is_err()
        );
    }
    entries
        .with_feature_for(&f.caller, child, feature, &f.authority, |held| {
            assert!(
                held.with_campaign_employer::<()>(|_, _, _| {
                    panic!("the ordinary feature reached an application policy")
                })
                .is_err()
            );
            Ok(())
        })
        .unwrap();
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

/// Exercise the production issuer across saved-goal entry, both person routes,
/// guarded computation and release, and denial of a different child.
pub(crate) fn assert_first_public_routes(
    profile: &Path,
    issuer: &dyn ApplicantAuthority,
    expected: ApplicantSelection,
    displaced_between_admissions: &Path,
    account_fence: &Path,
) {
    let caller = Caller {
        window: "main".into(),
        profile: profile.to_owned(),
    };
    let root = Entries::default();
    let feature = SavedGoalFeature::VerifiedOpenings;
    use crate::campaign::{
        ComputedPublicRead, Error as CampaignError, add_public_read_fixture_opening, complete_read,
        public_read_fixture, public_read_fixture_bytes, read_error,
    };
    use serde_json::{Value, json};
    let search = json!({"action":"search","terms":"firmware","continuation":null});
    let purpose = ApplicantPurpose::Feature(feature);
    let run = |child, request| {
        let pending = root
            .compute_read_for(caller.clone(), child, feature, issuer, |held| {
                ComputedPublicRead::compute_json(held, request)
            })
            .map_err(|failure| read_error(purpose, failure))?;
        let wire = complete_read(
            purpose,
            root.release_read_for(&caller, feature, pending, issuer, |held, computed| {
                computed.release(held)
            }),
        )?;
        serde_json::from_str::<Value>(&wire).map_err(|_| CampaignError::ReviewUnavailable)
    };
    // Missing store is unavailable on the active ordinary path, never an empty page.
    let initial = Uuid::new_v4();
    GoalStore::new(profile)
        .create_goal(CreateGoalInput {
            id: initial.to_string(),
            title: "Synthetic missing-store destination".into(),
            aim: None,
        })
        .unwrap();
    let parent = root.begin_open().unwrap();
    root.accept_goal_with_applicant(&caller, parent, initial, Some(issuer))
        .unwrap();
    let child = root
        .change_feature(&caller, parent, feature, false, issuer)
        .unwrap();
    assert!(public_read_fixture_bytes(profile).is_err());
    assert_eq!(
        run(child, search.clone()),
        Err(CampaignError::ReviewUnavailable)
    );
    assert!(public_read_fixture_bytes(profile).is_err());
    assert_eq!(root.get(&caller, child).unwrap().applicant, Some(expected));
    root.leave(&caller, child).unwrap();
    // Produce a completed official observation under a different saved goal
    // before native reads. The fixture never contacts a provider.
    let (producer, mut campaign_before) = public_read_fixture(profile);
    for agent in [false, true] {
        let goal = Uuid::new_v4();
        GoalStore::new(profile)
            .create_goal(CreateGoalInput {
                id: goal.to_string(),
                title: "Synthetic local role".to_owned(),
                aim: None,
            })
            .unwrap();
        let before = std::fs::read(profile.join("goals.sqlite3")).unwrap();
        let parent = root.begin_open().unwrap();
        let open = root
            .accept_goal_with_applicant(&caller, parent, goal, Some(issuer))
            .unwrap();
        assert_eq!(open.entry.as_deref(), Some(parent.to_string().as_str()));
        assert_eq!(root.get(&caller, parent).unwrap().applicant, Some(expected));
        assert!(
            root.with_company_shelf_for(
                &caller,
                parent,
                issuer,
                |_, _, _, _| -> Result<(), Unavailable> {
                    panic!("a Direct parent entered the company reader without its child")
                },
            )
            .is_err()
        );
        with_held_selection(
            issuer,
            ApplicantPurpose::PriorApplicationHistory,
            profile,
            goal,
            |held| {
                assert_eq!(held.selection()?, expected);
                assert!(held.assessment_writing_root().is_none());
                Ok(())
            },
        )
        .unwrap();
        let parent = if agent {
            Uuid::parse_str(
                &root
                    .transition(&caller, parent, Move::OpenAgent, |root, id| {
                        crate::goal_agent::original_person_session(root, &id.to_string())
                            .map(|_| ())
                            .map_err(|_| Unavailable)
                    })
                    .unwrap(),
            )
            .unwrap()
        } else {
            parent
        };
        let child = root
            .change_feature(&caller, parent, feature, false, issuer)
            .unwrap();
        // A public read never borrows a private directory. Both person routes
        // must reacquire the selected scope for each assessment purpose.
        for (access, directory) in [
            (purpose, false),
            (ApplicantPurpose::OpeningFacts, false),
            (ApplicantPurpose::OpeningReview, false),
            (ApplicantPurpose::OpeningCommit, true),
            (ApplicantPurpose::OpeningHistory, true),
        ] {
            let value = root
                .compute_with_purpose(caller.clone(), child, feature, access, issuer, |held| {
                    assert_eq!(held.applicant, expected);
                    assert!(!held.assessment_history_allowed);
                    assert_eq!(
                        held.assessment_facts_allowed,
                        matches!(
                            access,
                            ApplicantPurpose::OpeningFacts
                                | ApplicantPurpose::OpeningReview
                                | ApplicantPurpose::OpeningCommit
                        )
                    );
                    assert_eq!(held.assessment_root().is_ok(), directory);
                    if let Ok(file) = held.assessment_root() {
                        let info = file.metadata().unwrap();
                        assert!(info.is_dir());
                        assert_ne!(info.ino(), held.original_profile.metadata().unwrap().ino());
                    }
                    Ok(access)
                })
                .unwrap();
            assert!(value.purpose == access);
            root.release_for(&caller, feature, value, issuer, |held, issued| {
                assert!(issued == access);
                assert_eq!(
                    held.assessment_facts_allowed,
                    matches!(
                        access,
                        ApplicantPurpose::OpeningFacts
                            | ApplicantPurpose::OpeningReview
                            | ApplicantPurpose::OpeningCommit
                    )
                );
                assert_eq!(held.assessment_root().is_ok(), directory);
                held.check_current()
            })
            .unwrap();
        }
        assert!(
            root.with_feature_purpose_for(
                &caller,
                child,
                SavedGoalFeature::FollowedCompanies,
                ApplicantPurpose::OpeningCommit,
                issuer,
                |_| -> Result<(), Unavailable> {
                    panic!("an opening decision reached a different feature")
                }
            )
            .is_err()
        );

        // A genuine competing SQLite process wins before computation, then
        // separately before release. Both failures retain the same live child.
        with_busy_campaign(profile, || {
            assert_eq!(
                run(child, search.clone()),
                Err(CampaignError::ReviewUnavailable)
            );
        });
        let pending = root
            .compute_read_for(caller.clone(), child, feature, issuer, |held| {
                ComputedPublicRead::compute_json(held, search.clone())
            })
            .unwrap();
        with_busy_campaign(profile, || {
            assert_eq!(
                root.release_read_for(&caller, feature, pending, issuer, |held, computed| computed
                    .release(held)),
                Err(FeatureReadFailure::DomainUnavailable)
            );
        });
        assert_eq!(root.get(&caller, child).unwrap().applicant, Some(expected));
        let page = run(child, search.clone()).unwrap();
        let rows = page["openings"].as_array().unwrap();
        assert_eq!(rows.len(), 20);
        let reference = rows[0]["reference"].as_str().unwrap();
        let continuation = page["next"].clone();
        assert_eq!(continuation["offset"], 20);
        let next_request =
            json!({"action":"search","terms":"firmware","continuation":continuation});
        assert_eq!(
            run(child, next_request.clone()).unwrap()["openings"]
                .as_array()
                .unwrap()
                .len(),
            if agent { 2 } else { 1 }
        );
        let pending_next = root
            .compute_read_for(caller.clone(), child, feature, issuer, |held| {
                ComputedPublicRead::compute_json(held, next_request.clone())
            })
            .unwrap();
        assert_eq!(public_read_fixture_bytes(profile).unwrap(), campaign_before);
        // Produce an additional completed public observation through the real
        // controlled producer, outside the held read. This invalidates an actual
        // previously valid cursor, keeping the query, child and applicant fixed.
        add_public_read_fixture_opening(profile, producer, if agent { 23 } else { 22 });
        campaign_before = public_read_fixture_bytes(profile).unwrap();
        assert_eq!(
            complete_read(
                purpose,
                root.release_read_for(&caller, feature, pending_next, issuer, |held, computed| {
                    computed.release(held)
                })
            ),
            Err(CampaignError::StaleRevision)
        );
        assert_eq!(
            run(child, next_request.clone()),
            Err(CampaignError::StaleRevision)
        );
        with_busy_campaign(profile, || {
            assert_eq!(
                run(child, next_request.clone()),
                Err(CampaignError::ReviewUnavailable)
            );
        });
        let pending_stale_busy = root
            .compute_read_for(caller.clone(), child, feature, issuer, |held| {
                ComputedPublicRead::compute_json(held, next_request.clone())
            })
            .unwrap();
        with_busy_campaign(profile, || {
            assert_eq!(
                complete_read(
                    purpose,
                    root.release_read_for(
                        &caller,
                        feature,
                        pending_stale_busy,
                        issuer,
                        |held, computed| computed.release(held)
                    )
                ),
                Err(CampaignError::ReviewUnavailable)
            );
        });
        assert_eq!(
            run(child, next_request.clone()),
            Err(CampaignError::StaleRevision)
        );
        let restarted = run(child, search.clone()).unwrap();
        assert_ne!(restarted["next"], page["next"]);
        assert!(
            run(
                child,
                json!({"action":"search","terms":"firmware","continuation":restarted["next"]})
            )
            .is_ok()
        );
        assert!(
            !page
                .to_string()
                .contains("Synthetic producer goal must stay private")
        );
        let preview = run(child, json!({"action":"preview","reference":reference})).unwrap();
        assert_eq!(preview["status"], "available");
        assert!(preview.to_string().contains("Verified public example."));
        assert!(run(child, json!({"action":"history","continuation":null})).is_err());
        assert!(run(child, json!({"action":"check","original":{"review":{"version":1,"operationId":Uuid::new_v4(),"contextId":Uuid::new_v4(),"contextRevision":1,"reference":reference,"completeness":[]},"reviewDigest":"ab".repeat(32)}})).is_err());
        assert_eq!(public_read_fixture_bytes(profile).unwrap(), campaign_before);
        let pending = root
            .compute_for(caller.clone(), child, feature, issuer, |held| {
                assert_eq!(held.applicant, expected);
                assert_eq!(held.parent_generation, parent);
                assert!(!held.assessment_history_allowed);
                assert_eq!(
                    held.parent,
                    if agent {
                        FeatureParent::PersonAgent { session: parent }
                    } else {
                        FeatureParent::SavedGoal
                    }
                );
                held.check_current()?;
                Ok(held.applicant)
            })
            .unwrap();
        root.release_for(&caller, feature, pending, issuer, |held, selected| {
            assert_eq!(held.applicant, selected);
            held.check_current()
        })
        .unwrap();
        // A genuine local reader failure preserves the current protected child.
        assert!(
            root.compute_for::<()>(caller.clone(), child, feature, issuer, |_| Err(Unavailable))
                .is_err()
        );
        assert_eq!(root.get(&caller, child).unwrap().applicant, Some(expected));
        let pending = root
            .compute_read_for(caller.clone(), child, feature, issuer, |held| {
                ComputedPublicRead::compute_json(held, search.clone())
            })
            .unwrap();
        let stale_pending = root
            .compute_read_for(caller.clone(), child, feature, issuer, |held| {
                ComputedPublicRead::compute_json(held, next_request)
            })
            .unwrap();
        let returned = root
            .change_feature(&caller, child, feature, true, issuer)
            .unwrap();
        assert!(matches!(
            root.get(&caller, returned).unwrap().route,
            Route::Direct | Route::Agent { .. }
        ));
        assert!(
            root.release_read_for::<_, ()>(&caller, feature, pending, issuer, |_, _| panic!(
                "retired child reached native release"
            )) == Err(FeatureReadFailure::StaleParent)
        );
        assert_eq!(
            complete_read(
                purpose,
                root.release_read_for(&caller, feature, stale_pending, issuer, |held, computed| {
                    computed.release(held)
                })
            ),
            Err(CampaignError::StaleParent)
        );
        assert_eq!(
            std::fs::read(profile.join("goals.sqlite3")).unwrap(),
            before
        );
        root.leave(&caller, returned).unwrap();

        let fresh = root.begin_open().unwrap();
        root.accept_goal_with_applicant(&caller, fresh, goal, Some(issuer))
            .unwrap();
        let child = root
            .change_feature(&caller, fresh, feature, false, issuer)
            .unwrap();
        let pending = root
            .compute_read_for(caller.clone(), child, feature, issuer, |held| {
                ComputedPublicRead::compute_json(held, search.clone())
            })
            .unwrap();
        let failed_pending = with_busy_campaign(profile, || {
            root.compute_read_for(caller.clone(), child, feature, issuer, |held| {
                ComputedPublicRead::compute_json(held, search.clone())
            })
            .unwrap()
        });
        // The account fence can be acquired by another operation while the
        // response is pending. Monitoring retains no shared lock across the gap.
        use std::os::fd::AsRawFd;
        let exclusive = File::open(account_fence).unwrap();
        assert_eq!(
            unsafe { libc::flock(exclusive.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) },
            0
        );
        drop(exclusive);
        // A move followed by restoration still revokes the outstanding result.
        let displaced =
            displaced_between_admissions.with_file_name("temporarily-moved-pending-reader");
        std::fs::rename(displaced_between_admissions, &displaced).unwrap();
        std::fs::rename(&displaced, displaced_between_admissions).unwrap();
        assert!(
            root.release_read_for::<_, ()>(&caller, feature, pending, issuer, |_, _| panic!(
                "a displaced original reached release after restoration"
            )) == Err(FeatureReadFailure::StaleParent)
        );
        assert_eq!(
            root.release_read_for::<_, ()>(
                &caller,
                feature,
                failed_pending,
                issuer,
                |_, _| panic!("a domain failure cannot hide proof withdrawal")
            ),
            Err(FeatureReadFailure::StaleParent)
        );
        assert_eq!(root.get(&caller, child).unwrap().applicant, None);
        assert_eq!(run(child, search.clone()), Err(CampaignError::StaleParent));
        assert!(
            root.compute_for::<()>(caller.clone(), child, feature, issuer, |_| panic!(
                "retired selection was recovered on the old child"
            ))
            .is_err()
        );
        assert!(
            root.change_feature(&caller, child, feature, true, issuer)
                .is_err()
        );
        root.leave(&caller, child).unwrap();
        let fresh = root.begin_open().unwrap();
        root.accept_goal_with_applicant(&caller, fresh, goal, Some(issuer))
            .unwrap();
        let child = root
            .change_feature(&caller, fresh, feature, false, issuer)
            .unwrap();
        assert!(run(child, search.clone()).is_ok());
        std::fs::rename(displaced_between_admissions, &displaced).unwrap();
        assert_eq!(run(child, search.clone()), Err(CampaignError::StaleParent));
        std::fs::rename(&displaced, displaced_between_admissions).unwrap();
        assert_eq!(run(child, search.clone()), Err(CampaignError::StaleParent));
        root.leave(&caller, child).unwrap();
        assert_eq!(
            std::fs::read(profile.join("goals.sqlite3")).unwrap(),
            before
        );
    }
}

/// Expose a genuine computed public opening reply before its release. Each call opens a
/// fresh protected feature, runs the fixture's change after computation, and checks the wire.
pub(crate) fn with_first_public_reply_fixture(
    profile: &Path,
    issuer: &dyn ApplicantAuthority,
    expected: ApplicantSelection,
    exercise: impl FnOnce(&mut dyn FnMut(&mut dyn FnMut()) -> bool),
) {
    use crate::campaign::{
        ComputedPublicRead, Error as CampaignError, complete_read, public_read_fixture,
        public_read_fixture_bytes,
    };
    use serde_json::{Value, json};
    let caller = Caller {
        window: "main".into(),
        profile: profile.to_owned(),
    };
    let feature = SavedGoalFeature::VerifiedOpenings;
    let purpose = ApplicantPurpose::Feature(feature);
    let (_, postings_before) = public_read_fixture(profile);
    let goal = Uuid::new_v4();
    GoalStore::new(profile)
        .create_goal(CreateGoalInput {
            id: goal.to_string(),
            title: "Synthetic local role".to_owned(),
            aim: None,
        })
        .unwrap();
    let goals_before = std::fs::read(profile.join("goals.sqlite3")).unwrap();
    let root = Entries::default();
    exercise(&mut |between| {
        let parent = root.begin_open().unwrap();
        root.accept_goal_with_applicant(&caller, parent, goal, Some(issuer))
            .unwrap();
        let child = root
            .change_feature(&caller, parent, feature, false, issuer)
            .unwrap();
        assert_eq!(root.get(&caller, child).unwrap().applicant, Some(expected));
        let pending = root
            .compute_read_for(caller.clone(), child, feature, issuer, |held| {
                ComputedPublicRead::compute_json(
                    held,
                    json!({"action":"search","terms":"firmware","continuation":null}),
                )
            })
            .unwrap();
        assert!(
            pending.value.is_ok(),
            "a real opening page must compute before the pause"
        );
        between();
        let wire = complete_read(
            purpose,
            root.release_read_for(&caller, feature, pending, issuer, |held, computed| {
                computed.release(held)
            }),
        );
        let withheld = match wire {
            Err(CampaignError::StaleParent) => {
                assert_eq!(root.get(&caller, child).unwrap().applicant, None);
                true
            }
            Ok(wire) => {
                assert_eq!(root.get(&caller, child).unwrap().applicant, Some(expected));
                let page: Value = serde_json::from_str(&wire).unwrap();
                assert_eq!(page["openings"].as_array().unwrap().len(), 20);
                false
            }
            Err(other) => panic!("unexpected public opening reply: {other:?}"),
        };
        assert_eq!(public_read_fixture_bytes(profile).unwrap(), postings_before);
        assert_eq!(
            std::fs::read(profile.join("goals.sqlite3")).unwrap(),
            goals_before
        );
        root.leave(&caller, child).unwrap();
        withheld
    });
}

/// The test child owns an actual SQLite exclusive lock on its marked disposable fixture.
#[test]
#[ignore = "launched by the ordinary public reader contention fixture"]
fn hold_disposable_campaign_exclusive() {
    use std::io::{Read, Write};
    let root = std::path::PathBuf::from(std::env::var_os("KAREERO_ACCOUNT_REVIEW_CASE").unwrap());
    assert!(root.join("owned-test-case").is_file());
    let db = root.join("data/com.ejupilabs.kareero/campaigns.sqlite3");
    assert!(db.is_file());
    let connection =
        rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .unwrap();
    connection.execute_batch("BEGIN EXCLUSIVE").unwrap();
    println!("DISPOSABLE_CAMPAIGN_EXCLUSIVE");
    std::io::stdout().flush().unwrap();
    std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
    connection.execute_batch("ROLLBACK").unwrap();
}

fn with_busy_campaign<T>(profile: &Path, action: impl FnOnce() -> T) -> T {
    use std::{
        io::{BufRead, BufReader},
        process::{Command, Stdio},
    };
    let root = std::path::PathBuf::from(std::env::var_os("KAREERO_ACCOUNT_REVIEW_CASE").unwrap());
    assert_eq!(profile, root.join("data/com.ejupilabs.kareero"));
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "saved_goal_entries::feature::tests::hold_disposable_campaign_exclusive",
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    loop {
        line.clear();
        assert_ne!(
            stdout.read_line(&mut line).unwrap(),
            0,
            "exclusive lock fixture did not start"
        );
        if line.contains("DISPOSABLE_CAMPAIGN_EXCLUSIVE") {
            break;
        }
    }
    let result = action();
    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
    result
}

#[test]
fn a_missing_public_issuer_retires_only_the_exact_current_public_child() {
    let f = Fixture::new();
    let entries = Entries::default();
    let feature = SavedGoalFeature::VerifiedOpenings;
    let purpose = ApplicantPurpose::Feature(feature);
    let parent = f.open(&entries, Some(&f.authority));
    let selected = entries.get(&f.caller, parent).unwrap().applicant;
    assert!(selected.is_some());
    let unavailable = |caller: &Caller, handle, purpose| {
        entries
            .retire_unavailable_read_issuer(caller, handle, purpose)
            .unwrap();
    };
    unavailable(&f.caller, parent, purpose);
    assert_eq!(entries.get(&f.caller, parent).unwrap().applicant, selected);
    let company = entries
        .change_feature(
            &f.caller,
            parent,
            SavedGoalFeature::FollowedCompanies,
            false,
            &f.authority,
        )
        .unwrap();
    unavailable(&f.caller, company, purpose);
    entries
        .with_feature_for(
            &f.caller,
            company,
            SavedGoalFeature::FollowedCompanies,
            &f.authority,
            |held| {
                assert_eq!(Some(held.applicant), selected);
                Ok(())
            },
        )
        .unwrap();
    let direct = entries
        .change_feature(
            &f.caller,
            company,
            SavedGoalFeature::FollowedCompanies,
            true,
            &f.authority,
        )
        .unwrap();
    let agent = Uuid::parse_str(
        &entries
            .transition(&f.caller, direct, Move::OpenAgent, |_, _| Ok(()))
            .unwrap(),
    )
    .unwrap();
    unavailable(&f.caller, agent, purpose);
    assert_eq!(entries.get(&f.caller, agent).unwrap().applicant, selected);
    let first = entries
        .change_feature(&f.caller, agent, feature, false, &f.authority)
        .unwrap();
    let returned = entries
        .change_feature(&f.caller, first, feature, true, &f.authority)
        .unwrap();
    let current = entries
        .change_feature(&f.caller, returned, feature, false, &f.authority)
        .unwrap();
    let other = Caller {
        window: "other".into(),
        ..f.caller.clone()
    };
    unavailable(&other, current, purpose);
    unavailable(&f.caller, first, purpose);
    unavailable(&f.caller, current, ApplicantPurpose::AssessmentHistory);
    assert_eq!(entries.get(&f.caller, current).unwrap().applicant, selected);
    entries
        .with_feature_for(&f.caller, current, feature, &f.authority, |held| {
            assert_eq!(Some(held.applicant), selected);
            Ok(())
        })
        .unwrap();
    unavailable(&f.caller, current, purpose);
    assert_eq!(entries.get(&f.caller, current).unwrap().applicant, None);
    assert!(
        entries
            .with_feature_for::<()>(&f.caller, current, feature, &f.authority, |_| panic!(
                "retired child authorized again"
            ))
            .is_err()
    );
    assert!(
        entries
            .change_feature(&f.caller, current, feature, true, &f.authority)
            .is_err()
    );
    entries.leave(&f.caller, current).unwrap();
    let fresh = f.open(&entries, Some(&f.authority));
    assert!(
        entries
            .change_feature(&f.caller, fresh, feature, false, &f.authority)
            .is_ok()
    );
}

#[test]
fn a_missing_personal_issuer_retires_only_its_current_verified_opening_child() {
    let f = Fixture::new();
    let entries = Entries::default();
    let feature = SavedGoalFeature::VerifiedOpenings;
    let other = Caller {
        window: "other".into(),
        ..f.caller.clone()
    };
    for purpose in [
        ApplicantPurpose::OpeningFacts,
        ApplicantPurpose::OpeningReview,
        ApplicantPurpose::OpeningCommit,
        ApplicantPurpose::OpeningHistory,
    ] {
        let parent = f.open(&entries, Some(&f.authority));
        let selected = entries.get(&f.caller, parent).unwrap().applicant;
        entries
            .retire_unavailable_read_issuer(&f.caller, parent, purpose)
            .unwrap();
        assert_eq!(entries.get(&f.caller, parent).unwrap().applicant, selected);
        let child = entries
            .change_feature(&f.caller, parent, feature, false, &f.authority)
            .unwrap();
        for (caller, stale) in [(&other, child), (&f.caller, parent)] {
            entries
                .retire_unavailable_read_issuer(caller, stale, purpose)
                .unwrap();
        }
        assert_eq!(entries.get(&f.caller, child).unwrap().applicant, selected);
        entries
            .retire_unavailable_read_issuer(&f.caller, child, purpose)
            .unwrap();
        assert_eq!(entries.get(&f.caller, child).unwrap().applicant, None);
        assert!(
            entries
                .with_feature_for::<()>(&f.caller, child, feature, &f.authority, |_| {
                    panic!("retired child reached another feature visit")
                })
                .is_err()
        );
    }
}

mod company_shelf;
pub(crate) use company_shelf::{
    assert_company_shelf_fresh_child, assert_company_shelf_wire, company_shelf_and_action,
};
mod personal_opening;
pub(crate) use personal_opening::{
    PersonalOpeningEvidence, assert_personal_opening_cycle,
    assert_personal_opening_directory_capacity, write_personal_opening_cycle,
};
