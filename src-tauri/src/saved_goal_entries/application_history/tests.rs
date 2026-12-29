use super::*;
use crate::saved_goal_entries::{ApplicantSelection, HeldApplicantSelection, Move};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

struct ControlledApplicant {
    original: File,
    selection: ApplicantSelection,
    active: AtomicBool,
}

impl ApplicantAuthority for ControlledApplicant {
    fn permits(&self, _: ApplicantPurpose) -> bool {
        true
    }
    fn with_hold(
        &self,
        _: &Path,
        _: Uuid,
        visit: &mut dyn FnMut(&dyn HeldApplicantSelection) -> Result<(), Unavailable>,
    ) -> Result<(), Unavailable> {
        visit(&ControlledSelection(self))
    }
}
struct ControlledSelection<'a>(&'a ControlledApplicant);
impl HeldApplicantSelection for ControlledSelection<'_> {
    fn original_profile(&self) -> &File {
        &self.0.original
    }
    fn selection(&self) -> Result<ApplicantSelection, Unavailable> {
        self.0
            .active
            .load(Ordering::Acquire)
            .then_some(self.0.selection)
            .ok_or(Unavailable)
    }
}

fn copy_profile(from: &Path, profile: &Path) {
    fs::create_dir(profile).unwrap();
    fs::set_permissions(profile, fs::metadata(from).unwrap().permissions()).unwrap();
    for member in fs::read_dir(from).unwrap() {
        let member = member.unwrap();
        assert!(member.file_type().unwrap().is_file());
        fs::copy(member.path(), profile.join(member.file_name())).unwrap();
    }
}

fn contents(profile: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fs::read_dir(profile)
        .unwrap()
        .map(|member| {
            let path = member.unwrap().path();
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect()
}

fn uuid(value: &Value) -> Uuid {
    value.as_str().unwrap().parse().unwrap()
}

struct Workspace {
    caller: Caller,
    applicant: ControlledApplicant,
    goal: Uuid,
    rows: Vec<ShortlistRow>,
}
impl Workspace {
    fn new(profile: PathBuf, owner: &Value) -> Self {
        let applicant = ControlledApplicant {
            original: File::open(&profile).unwrap(),
            selection: ApplicantSelection {
                applicant_id: uuid(&owner["owner"]),
                enrollment_generation: Uuid::new_v4(),
                selection_generation: Uuid::new_v4(),
            },
            active: AtomicBool::new(true),
        };
        let rows = owner["occurrences"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| ShortlistRow {
                assessment_id: uuid(&item["candidate"]["assessmentId"]),
                campaign_id: uuid(&item["candidate"]["campaignId"]),
            })
            .collect();
        Self {
            caller: Caller {
                window: "main".into(),
                profile,
            },
            applicant,
            goal: uuid(&owner["goal"]),
            rows,
        }
    }
    fn parent(
        &self,
        entries: &Entries,
        goal: Uuid,
        issuer: Option<&dyn ApplicantAuthority>,
    ) -> Uuid {
        let parent = entries.begin_open().unwrap();
        entries
            .accept_goal_with_applicant(&self.caller, parent, goal, issuer)
            .unwrap();
        parent
    }
    fn enter(
        &self,
        entries: &Entries,
        parent: Uuid,
        row: ShortlistRow,
    ) -> Result<Uuid, Unavailable> {
        entries.open_application_history(&self.caller, parent, row, &self.applicant)
    }
    fn read(
        &self,
        entries: &Entries,
        child: Uuid,
    ) -> Result<(Uuid, String, PostingReference), Unavailable> {
        entries.with_application_history(&self.caller, child, &self.applicant, |held, posting| {
            held.check_current()?;
            Ok((
                held.applicant.applicant_id,
                posting.version.identity.posting_id.clone(),
                posting.reference(held.goal),
            ))
        })
    }
}

/// Keep the same History child and physical Campaign file across a normal reassessment.
pub(crate) fn compare_history_before_and_after_reassessment(
    root: &Path,
    owner: &Value,
    changing_goal: Uuid,
    earlier: ShortlistRow,
    replace: impl FnOnce() -> ShortlistRow,
) -> Value {
    let applicant = Workspace::new(root.to_owned(), owner);
    let entries = Entries::default();
    let direct = applicant.parent(&entries, changing_goal, Some(&applicant.applicant));
    let already_open = applicant.enter(&entries, direct, earlier).unwrap();
    let (_, original_id, original_ref) = applicant.read(&entries, already_open).unwrap();
    assert_eq!(original_id, "42");

    let newer = replace();
    assert_ne!(earlier.assessment_id, newer.assessment_id);
    // Recheck the open child first, before any navigation can retire it.
    assert!(applicant.read(&entries, already_open).is_err());
    let direct = entries
        .return_to_saved_goal(&applicant.caller, already_open, &applicant.applicant)
        .unwrap();
    assert!(applicant.enter(&entries, direct, earlier).is_err());
    let current = applicant.enter(&entries, direct, newer).unwrap();
    let (_, replacement_id, replacement_ref) = applicant.read(&entries, current).unwrap();
    assert_eq!(replacement_id, original_id);
    assert_eq!(replacement_ref.source_url, original_ref.source_url);
    assert_eq!(replacement_ref.goal_title, original_ref.goal_title);

    let independent = applicant.parent(&entries, applicant.goal, Some(&applicant.applicant));
    let unchanged = applicant
        .enter(&entries, independent, applicant.rows[0])
        .unwrap();
    let (_, other_id, other_ref) = applicant.read(&entries, unchanged).unwrap();
    assert_eq!(other_id, original_id);
    assert_eq!(other_ref.source_url, original_ref.source_url);
    assert_ne!(other_ref.goal_title, original_ref.goal_title);
    serde_json::json!({
        "originalChild": already_open, "originalAssessment": earlier.assessment_id,
        "newerAssessment": newer.assessment_id, "otherGoalAssessment": applicant.rows[0].assessment_id,
        "originalPosting": original_ref, "replacementPosting": replacement_ref, "otherGoalPosting": other_ref,
        "recheckedOriginalBeforeNavigation": "unavailable", "newEntryWithOriginalRow": "unavailable"
    })
}

/// Uses private copies of the real controlled Campaign and uncertain-attempt fixture.
#[test]
#[ignore = "requires the previously produced original prior-application fixture"]
fn selected_namesakes_and_foreign_workspaces_keep_separate_history_after_campaign_expiry() {
    let source = PathBuf::from(
        std::env::var_os("KAREERO_PRIOR_APPLICATION_FIXTURE").expect("original fixture required"),
    );
    let saved: Value =
        serde_json::from_slice(&fs::read(source.join("saved-official-occurrences.json")).unwrap())
            .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let make = |name: &str, owner: &str| {
        let profile = temp.path().join(name);
        copy_profile(&source.join(name), &profile);
        Workspace::new(profile, &saved[owner])
    };
    let a = make("app-profile", "first");
    let b = make("second-app-profile", "second");
    // The local Campaign has expired, but its original publication and assessment remain saved.
    let campaign_file = a.caller.profile.join("campaigns.sqlite3");
    let db = rusqlite::Connection::open(&campaign_file).unwrap();
    let plan: String = db
        .query_row(
            "SELECT plan FROM campaigns WHERE id=?1",
            [a.rows[0].campaign_id.to_string()],
            |r| r.get(0),
        )
        .unwrap();
    let mut plan: Value = serde_json::from_str(&plan).unwrap();
    plan["expiresAt"] = Value::from(1);
    assert_eq!(
        db.execute(
            "UPDATE campaigns SET plan=?1 WHERE id=?2",
            [plan.to_string(), a.rows[0].campaign_id.to_string()]
        )
        .unwrap(),
        1
    );
    drop(db);
    let unchanged_a = contents(&a.caller.profile);
    let unchanged_b = contents(&b.caller.profile);
    let entries = Entries::default();
    let unbound = a.parent(&entries, a.goal, None);
    assert!(a.enter(&entries, unbound, a.rows[0]).is_err());
    let other_goal = a.parent(&entries, uuid(&saved["otherGoal"]), Some(&a.applicant));
    assert!(a.enter(&entries, other_goal, a.rows[0]).is_err());
    let parent = a.parent(&entries, a.goal, Some(&a.applicant));
    assert!(a.enter(&entries, parent, b.rows[0]).is_err());
    assert!(
        entries
            .open_application_history(&a.caller, parent, a.rows[0], &b.applicant)
            .is_err()
    );
    let first = a.enter(&entries, parent, a.rows[0]).unwrap();
    let (a_owner, posting, reference) = a.read(&entries, first).unwrap();
    assert_eq!(posting, "42");
    assert_eq!(
        reference.source_url,
        saved["first"]["occurrences"][0]["sourceUrl"]
    );
    let parent = entries
        .return_to_saved_goal(&a.caller, first, &a.applicant)
        .unwrap();
    let sibling = a.enter(&entries, parent, a.rows[1]).unwrap();
    assert!(a.read(&entries, first).is_err());
    entries.leave(&a.caller, first).unwrap();
    let (_, posting, sibling_ref) = a.read(&entries, sibling).unwrap();
    assert_eq!(posting, "43");
    assert_eq!(reference.title, sibling_ref.title);
    assert_eq!(reference.organization, sibling_ref.organization);
    assert_ne!(reference.source_url, sibling_ref.source_url);
    a.applicant.active.store(false, Ordering::Release);
    assert!(a.read(&entries, sibling).is_err());
    a.applicant.active.store(true, Ordering::Release);
    let direct = entries
        .return_to_saved_goal(&a.caller, sibling, &a.applicant)
        .unwrap();
    let agent = entries
        .transition(&a.caller, direct, Move::OpenAgent, |_, _| Ok(()))
        .unwrap()
        .parse()
        .unwrap();
    assert!(a.enter(&entries, agent, a.rows[0]).is_err());
    let parent = b.parent(&entries, b.goal, Some(&b.applicant));
    assert!(b.enter(&entries, parent, a.rows[0]).is_err());
    let child = b.enter(&entries, parent, b.rows[0]).unwrap();
    let (b_owner, posting, foreign_ref) = b.read(&entries, child).unwrap();
    assert_ne!(a_owner, b_owner);
    assert_eq!(posting, "42");
    assert_eq!(reference.source_url, foreign_ref.source_url);
    assert!(a.read(&entries, child).is_err());
    // A replacement may have the same records. The already-issued child owns the original file.
    let campaign = b.caller.profile.join("campaigns.sqlite3");
    let retired = temp.path().join("retired-campaign.sqlite3");
    fs::rename(&campaign, &retired).unwrap();
    fs::copy(&retired, &campaign).unwrap();
    assert!(b.read(&entries, child).is_err());
    let direct = entries
        .return_to_saved_goal(&b.caller, child, &b.applicant)
        .unwrap();
    let successor = b.enter(&entries, direct, b.rows[0]).unwrap();
    assert!(b.read(&entries, successor).is_ok());
    assert_eq!(contents(&a.caller.profile), unchanged_a);
    assert_eq!(contents(&b.caller.profile), unchanged_b);
    assert_eq!(
        fs::read(a.caller.profile.join("goal-agent.sqlite3")).unwrap(),
        fs::read(source.join("app-profile/goal-agent.sqlite3")).unwrap()
    );
}

#[test]
#[ignore = "requires the mixed native Campaign workload with a newer skipped assessment"]
fn a_skipped_newer_assessment_replaces_only_the_same_goal_and_official_posting() {
    let source = PathBuf::from(std::env::var_os("KAREERO_PRIOR_APPLICATION_FIXTURE").unwrap());
    let saved: Value =
        serde_json::from_slice(&fs::read(source.join("saved-official-occurrences.json")).unwrap())
            .unwrap();
    let mixed: Value =
        serde_json::from_slice(&fs::read(source.join("both-goals-saved-postings.json")).unwrap())
            .unwrap();
    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("workspace");
    copy_profile(&source.join("app-profile"), &profile);
    let applicant = Workspace::new(profile, &saved["first"]);
    let entries = Entries::default();
    let other_goal = uuid(&mixed["otherGoal"]);
    let parent = applicant.parent(&entries, other_goal, Some(&applicant.applicant));
    let superseded = ShortlistRow {
        campaign_id: uuid(&mixed["otherCampaign"]),
        assessment_id: uuid(&mixed["supersededAssessment"]),
    };
    assert!(applicant.enter(&entries, parent, superseded).is_err());
    let newer = &mixed["newerIneligibleAssessment"];
    assert_eq!(newer["disposition"], "skipped");
    let child = applicant
        .enter(
            &entries,
            parent,
            ShortlistRow {
                campaign_id: uuid(&newer["campaignId"]),
                assessment_id: uuid(&newer["assessmentId"]),
            },
        )
        .unwrap();
    let (_, identity, selected) = applicant.read(&entries, child).unwrap();
    assert_eq!(identity, "42");
    assert_eq!(selected.source_url, newer["sourceUrl"]);
    assert_eq!(Some(selected.title.as_str()), newer["title"].as_str());
    assert_eq!(
        selected.organization.as_deref(),
        newer["organization"].as_str()
    );

    let first = applicant.parent(&entries, applicant.goal, Some(&applicant.applicant));
    let old_goal_posting = applicant.enter(&entries, first, applicant.rows[0]).unwrap();
    let (_, same_official_id, other) = applicant.read(&entries, old_goal_posting).unwrap();
    assert_eq!(same_official_id, identity);
    assert_eq!(other.source_url, selected.source_url);
    assert_ne!(other.goal_title, selected.goal_title);
}

pub(crate) fn with_fixture_selected_posting<T>(
    profile: &Path,
    owner: &Value,
    occurrence: usize,
    work: impl FnOnce(&HeldSavedGoal<'_>, &OwnedPosting) -> T,
) -> T {
    with_fixture_report_form(profile, owner, occurrence, |held, posting, _, _| {
        work(held, posting)
    })
    .unwrap()
}

pub(crate) fn with_fixture_report_form<T>(
    profile: &Path,
    owner: &Value,
    occurrence: usize,
    work: impl FnOnce(
        &HeldSavedGoal<'_>,
        &OwnedPosting,
        &crate::prior_application_history::OriginalReportForm,
        &AtomicBool,
    ) -> T,
) -> Result<T, Unavailable> {
    with_fixture_history_child(
        profile,
        owner,
        occurrence,
        |held, posting, original, active| work(held, posting, &original.form, active),
    )
}

pub(crate) fn with_fixture_history_child<T>(
    profile: &Path,
    owner: &Value,
    occurrence: usize,
    work: impl FnOnce(&HeldSavedGoal<'_>, &OwnedPosting, &OriginalPosting, &AtomicBool) -> T,
) -> Result<T, Unavailable> {
    let workspace = Workspace::new(profile.to_path_buf(), owner);
    let entries = Entries::default();
    let direct = workspace.parent(&entries, workspace.goal, Some(&workspace.applicant));
    let child = workspace
        .enter(&entries, direct, workspace.rows[occurrence])
        .unwrap();
    entries.with_original_application_history(
        &workspace.caller,
        child,
        &workspace.applicant,
        |held, posting, original| Ok(work(held, posting, original, &workspace.applicant.active)),
    )
}

/// Reopen the same real posting after returning to its Direct goal, retaining the
/// same window, actual applicant selection and registry throughout both reads.
pub(crate) fn with_fixture_reopened_history<T>(
    profile: &Path,
    owner: &Value,
    first: impl FnOnce(&HeldSavedGoal<'_>, &OwnedPosting, &OriginalPosting) -> T,
    reopened: impl FnOnce(&HeldSavedGoal<'_>, &OwnedPosting, &OriginalPosting, T),
) {
    let workspace = Workspace::new(profile.to_path_buf(), owner);
    let entries = Entries::default();
    let direct = workspace.parent(&entries, workspace.goal, Some(&workspace.applicant));
    let child = workspace
        .enter(&entries, direct, workspace.rows[0])
        .unwrap();
    let result = entries
        .with_original_application_history(
            &workspace.caller,
            child,
            &workspace.applicant,
            |held, posting, original| Ok(first(held, posting, original)),
        )
        .unwrap();
    let direct = entries
        .return_to_saved_goal(&workspace.caller, child, &workspace.applicant)
        .unwrap();
    assert!(workspace.read(&entries, child).is_err());
    let next = workspace
        .enter(&entries, direct, workspace.rows[0])
        .unwrap();
    assert_ne!(child, next);
    entries
        .with_original_application_history(
            &workspace.caller,
            next,
            &workspace.applicant,
            |held, posting, original| {
                reopened(held, posting, original, result);
                Ok(())
            },
        )
        .unwrap();
}

/// A real leave command requests the current child while its native Save still owns
/// the route. Record that the command encounters the occupied navigation mutex,
/// then verify the original child is unusable once the waiting command completes.
pub(crate) fn with_fixture_navigation_during_save<T>(
    profile: &Path,
    owner: &Value,
    work: impl FnOnce(
        &HeldSavedGoal<'_>,
        &OwnedPosting,
        &crate::prior_application_history::OriginalReportForm,
        &dyn Fn(private_sqlite::PreparedPairUse) -> bool,
    ) -> T,
) -> T {
    use std::{cell::Cell, sync::mpsc, thread, time::Duration};
    let workspace = Workspace::new(profile.to_path_buf(), owner);
    let entries = Entries::default();
    let direct = workspace.parent(&entries, workspace.goal, Some(&workspace.applicant));
    let child = workspace
        .enter(&entries, direct, workspace.rows[0])
        .unwrap();
    let (begin, requested) = mpsc::channel::<()>();
    let (observed, waiting) = mpsc::channel::<()>();
    let queued = Cell::new(false);
    let terminal = Cell::new(false);
    thread::scope(|threads| {
        let caller = &workspace.caller;
        let registry = &entries;
        let leave = threads.spawn(move || {
            requested
                .recv_timeout(Duration::from_secs(8))
                .expect("Save must reach its header boundary");
            assert!(matches!(
                registry.0.try_lock(),
                Err(std::sync::TryLockError::WouldBlock)
            ));
            observed.send(()).unwrap();
            registry.leave(caller, child).unwrap();
        });
        let result = entries
            .with_original_application_history(
                caller,
                child,
                &workspace.applicant,
                |held, posting, original| {
                    let at_cut = |at| {
                        if at == private_sqlite::PreparedPairUse::BeforeHeaderInvalidation
                            && !queued.replace(true)
                        {
                            begin.send(()).unwrap();
                            waiting.recv_timeout(Duration::from_secs(8)).unwrap();
                        }
                        if at == private_sqlite::PreparedPairUse::AfterClose && queued.get() {
                            terminal.set(true);
                        }
                        workspace.applicant.active.load(Ordering::Acquire)
                    };
                    Ok(work(held, posting, &original.form, &at_cut))
                },
            )
            .unwrap();
        leave.join().unwrap();
        assert!(terminal.get());
        assert!(workspace.read(&entries, child).is_err());
        result
    })
}
