use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::route_checks,
    prior_application_history::{ReportSettlementLease, ReportWritingNamespace, ask_report_write},
    saved_goal_entries::{ApplicantSelection, HeldApplicantSelection, Move},
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

mod accepted_campaign_mail;
mod report_response_input;
mod report_revisions_visit;
mod stopped_reports;
mod visits_in_order;
pub(crate) use accepted_campaign_mail::{
    AcceptedCampaignMailEvidence, read_accepted_campaign_mail, write_accepted_campaign_mail,
};
pub(crate) use report_revisions_visit::{
    change_ordinary_reports, read_the_recovered_personal_report_after_restart,
    resolve_the_interrupted_personal_report_after_restart, retain_the_interrupted_personal_report,
    retry_the_verified_personal_report_after_restart, verify_ordinary_report_changes,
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

#[test]
fn the_personal_return_rejects_lost_ownership_and_transfers_without_an_unavailable_private_read() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let profile = temp.path().join("profile");
    fs::create_dir(&profile).unwrap();
    fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
    let (goal, rows) = crate::campaign::save_personal_report_occurrences(&profile);
    let applicant = Workspace {
        caller: Caller {
            window: "main".into(),
            profile: profile.clone(),
        },
        applicant: ControlledApplicant {
            original: File::open(&profile).unwrap(),
            selection: ApplicantSelection {
                applicant_id: Uuid::new_v4(),
                enrollment_generation: Uuid::new_v4(),
                selection_generation: Uuid::new_v4(),
            },
            active: AtomicBool::new(true),
        },
        goal,
        rows: rows.to_vec(),
    };
    let entries = Entries::default();
    let open = || {
        let direct = applicant.parent(&entries, applicant.goal, Some(&applicant.applicant));
        applicant
            .enter(&entries, direct, applicant.rows[0])
            .unwrap()
    };
    let original = open();
    applicant.applicant.active.store(false, Ordering::Release);
    assert!(
        entries
            .return_personal_application_history(&applicant.caller, original, &applicant.applicant)
            .is_err()
    );
    applicant.applicant.active.store(true, Ordering::Release);

    let child = open();
    let files = contents(&profile);
    let wrong_window = Caller {
        window: "other".into(),
        profile: profile.clone(),
    };
    assert!(
        entries
            .return_personal_application_history(&wrong_window, child, &applicant.applicant)
            .is_err()
    );
    let returned = entries
        .return_personal_application_history(&applicant.caller, child, &applicant.applicant)
        .unwrap();
    assert_ne!(returned.entry, child);
    assert_eq!(
        serde_json::to_value(&returned).unwrap(),
        serde_json::json!({"entry": returned.entry, "summary": null})
    );
    assert!(
        entries
            .return_personal_application_history(&applicant.caller, child, &applicant.applicant)
            .is_err()
    );
    assert!(
        entries
            .return_personal_application_history(
                &applicant.caller,
                returned.entry,
                &applicant.applicant
            )
            .is_err()
    );
    assert_eq!(contents(&profile), files);
    assert!(
        applicant
            .enter(&entries, returned.entry, applicant.rows[1])
            .is_ok()
    );
}

#[test]
fn personal_history_return_input_contains_only_the_existing_child_handle() {
    let entry = Uuid::new_v4();
    let input: EntryInput = serde_json::from_value(serde_json::json!({"entry": entry})).unwrap();
    assert_eq!(handle(input).unwrap(), entry);
    for value in [
        serde_json::json!({"entry": entry, "row": {"campaignId": entry, "assessmentId": entry}}),
        serde_json::json!({"entry": entry, "summary": null}),
        serde_json::json!({"entry": entry, "applicant": entry}),
        serde_json::json!({}),
    ] {
        assert!(serde_json::from_value::<EntryInput>(value).is_err());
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

/// The actual native applicant and original Direct History child supply every
/// report operation. External discovery and posting content are supplied offline;
/// the actual settled applicant profile retains all native Campaign records.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct OrdinaryReportEvidence {
    goal: Uuid,
    campaign: Uuid,
    assessment: Uuid,
    namesake_assessment: Uuid,
    campaign_attempt: Uuid,
    requests: Vec<Value>,
    receipts: Vec<Value>,
    unrelated: BTreeMap<String, String>,
}

fn report_entry(
    profile: &Path,
    config: &Path,
    goal: Uuid,
    row: ShortlistRow,
    role: &str,
) -> (
    Entries,
    Caller,
    crate::applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority,
    Uuid,
) {
    open_report_entry(profile, config, goal, row, |phase| {
        println!("\nKAREERO_REPORT_PROGRESS {role} {phase}");
    })
}

fn open_report_entry(
    profile: &Path,
    config: &Path,
    goal: Uuid,
    row: ShortlistRow,
    mut progress: impl FnMut(&str),
) -> (
    Entries,
    Caller,
    crate::applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority,
    Uuid,
) {
    use crate::applicant_enrollment_bootstrap::linux::anchor::FirstApplicantAuthority;
    let authority = FirstApplicantAuthority::new(config.to_path_buf());
    let entries = Entries::default();
    let caller = Caller {
        window: "main".into(),
        profile: profile.to_path_buf(),
    };
    let direct = entries.begin_open().unwrap();
    entries
        .accept_goal_with_applicant(&caller, direct, goal, Some(&authority))
        .unwrap();
    let captured = entries.get(&caller, direct).unwrap().applicant.unwrap();
    authority
        .with_purpose_hold(
            ApplicantPurpose::PriorApplicationHistory,
            profile,
            goal,
            &mut |held| {
                assert_eq!(held.selection()?, captured);
                Ok(())
            },
        )
        .unwrap();
    progress("applicant");
    let child = entries
        .open_application_history(&caller, direct, row, &authority)
        .unwrap();
    entries
        .with_application_history(&caller, child, &authority, |held, posting| {
            assert_eq!(held.applicant, captured);
            assert_eq!(posting.assessment_id, row.assessment_id);
            assert_eq!(posting.binding.campaign_id, row.campaign_id);
            held.check_current()
        })
        .unwrap();
    progress("history");
    (entries, caller, authority, child)
}

fn unrelated_report_state(profile: &Path, config: &Path) -> BTreeMap<String, String> {
    use sha2::{Digest, Sha256};
    fn walk(root: &Path, current: &Path, scope: &str, hashes: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(current).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                walk(root, &path, scope, hashes);
                continue;
            }
            assert!(kind.is_file(), "unexpected original fixture object");
            if matches!(
                entry.file_name().to_str().unwrap(),
                "prior-application-reports.owner"
                    | "prior-application-reports.spent"
                    | "prior-application-reports.sqlite3"
                    | "prior-application-reports.sqlite3-journal"
            ) {
                continue;
            }
            let label = format!(
                "{scope}/{}",
                path.strip_prefix(root).unwrap().to_str().unwrap()
            );
            let digest = format!("{:x}", Sha256::digest(fs::read(&path).unwrap()));
            assert!(hashes.insert(label, digest).is_none());
        }
    }
    let mut result = BTreeMap::new();
    walk(profile, profile, "profile", &mut result);
    walk(config, config, "config", &mut result);
    result
}

pub(crate) fn accept_company_extension_in_report_fixture(
    profile: &Path,
    config: &Path,
    evidence: &mut OrdinaryReportEvidence,
) {
    let after = unrelated_report_state(profile, config);
    assert!(evidence.unrelated.keys().eq(after.keys()));
    for (name, original) in &evidence.unrelated {
        let extension_file = name == "config/applicant-enrollment/applicant-preparation.log"
            || (name.starts_with("profile/")
                && (name.ends_with("/applicant-registry.sqlite3")
                    || name.ends_with("/applicant-registry.sqlite3-journal")));
        assert!(extension_file || after.get(name) == Some(original));
    }
    evidence.unrelated = after;
}

fn assert_campaign_email(
    entries: &Entries,
    caller: &Caller,
    authority: &dyn ApplicantAuthority,
    child: Uuid,
    posting: &Value,
    attempt: Option<Uuid>,
) {
    let body = entries
        .read_original_campaign_email(caller, child, authority)
        .unwrap();
    let actual: Value = serde_json::from_str(&body).unwrap();
    let expected = match attempt {
        Some(reference) => {
            assert_eq!(posting["title"], "Synthetic bakery posting");
            serde_json::json!({
                "status": "uncertain", "posting": posting, "reference": reference,
                "preview": "Synthetic bakery posting", "receipt": null,
            })
        }
        None => serde_json::json!({ "status": "proved_empty", "posting": posting }),
    };
    assert!(
        actual == expected,
        "Campaign email returned a different posting or attempt"
    );
}

pub(crate) fn write_ordinary_reports(profile: &Path, config: &Path) -> OrdinaryReportEvidence {
    use crate::prior_application_history::ReportRequest;
    let (goal, [row, namesake_row], campaign_attempt) =
        crate::campaign::save_report_email_occurrences(profile);
    assert_eq!(namesake_row.campaign_id, row.campaign_id);
    assert_ne!(namesake_row.assessment_id, row.assessment_id);
    println!("\nKAREERO_REPORT_PROGRESS writer campaign");
    let (entries, caller, authority, child) = report_entry(profile, config, goal, row, "writer");
    let entries = Arc::new(entries);
    let before = unrelated_report_state(profile, config);
    let read = |child| -> Value {
        serde_json::from_str(
            &entries
                .with_original_history_authority(&caller, child, &authority, read_personal_report)
                .unwrap(),
        )
        .unwrap()
    };
    let offer = |child| -> Value {
        serde_json::from_str(
            &entries
                .with_original_history_authority(&caller, child, &authority, offer_personal_report)
                .unwrap(),
        )
        .unwrap()
    };
    let effect = |child, request: &Value, save: bool| -> Result<Value, Unavailable> {
        let request: ReportRequest = serde_json::from_value(request.clone()).unwrap();
        let body = entries.with_original_history_authority(
            &caller,
            child,
            &authority,
            |held, posting, original, selected| {
                if save {
                    save_personal_report(held, posting, original, selected, &request)
                } else {
                    check_personal_report(held, posting, selected, &request)
                }
            },
        )?;
        Ok(serde_json::from_str(&body).unwrap())
    };
    let empty = read(child);
    assert_eq!(empty["kind"], "available");
    assert_eq!(empty["newReport"], "offered");
    assert_eq!(empty["reports"], serde_json::json!([]));
    assert_eq!(empty["originals"], serde_json::json!([]));
    assert_campaign_email(
        &entries,
        &caller,
        &authority,
        child,
        &empty["posting"],
        Some(campaign_attempt),
    );
    println!("\nKAREERO_REPORT_PROGRESS writer empty");
    let first = offer(child);
    assert!(first["posting"] == empty["posting"]);
    println!("\nKAREERO_REPORT_PROGRESS writer offer");
    let first_request = serde_json::json!({"requestId": first["requestId"], "reportedChannel":"unknown", "applicationDate":null});
    let mut invalid = first_request.clone();
    invalid["applicationDate"] = Value::from("2025-02-29");
    assert!(effect(child, &invalid, true).is_err());
    assert_eq!(read(child)["reports"], serde_json::json!([]));
    println!("\nKAREERO_REPORT_PROGRESS writer invalid_date");
    // Discard the first Save response and recover only by the passive original Check.
    let _ = route_checks::few_in_each_answer_of_a_first_save(|| {
        effect(child, &first_request, true).unwrap()
    });
    println!("\nKAREERO_REPORT_PROGRESS writer first_save");
    let first_receipt = effect(child, &first_request, false).unwrap();
    assert_eq!(first_receipt["kind"], "committed_original");
    assert!(first_receipt["requestId"] == first_request["requestId"]);
    assert!(first_receipt["posting"] == first["posting"]);
    assert_eq!(first_receipt["report"]["reportedChannel"], "unknown");
    assert_eq!(first_receipt["report"]["applicationDate"], Value::Null);
    assert_campaign_email(
        &entries,
        &caller,
        &authority,
        child,
        &first_receipt["posting"],
        Some(campaign_attempt),
    );
    println!("\nKAREERO_REPORT_PROGRESS writer first_check");
    assert!(effect(child, &first_request, true).unwrap() == first_receipt);
    println!("\nKAREERO_REPORT_PROGRESS writer replay");
    let mut changed = first_request.clone();
    changed["reportedChannel"] = Value::from("email");
    assert!(effect(child, &changed, true).is_err());
    println!("\nKAREERO_REPORT_PROGRESS writer conflict");
    let second = offer(child);
    assert!(second["posting"] == first["posting"] && second["requestId"] != first["requestId"]);
    println!("\nKAREERO_REPORT_PROGRESS writer second_offer");
    let second_request = serde_json::json!({"requestId":second["requestId"],"reportedChannel":"email","applicationDate":"2024-02-29"});
    let [second_receipt, repeated] =
        visits_in_order::save_twice_at_once(&entries, &caller, child, &second_request);
    assert!(repeated == second_receipt);
    assert_eq!(second_receipt["kind"], "committed_original");
    assert!(second_receipt["report"]["reportId"] != first_receipt["report"]["reportId"]);
    assert_eq!(second_receipt["report"]["applicationDate"], "2024-02-29");
    println!("\nKAREERO_REPORT_PROGRESS writer second_save");
    let reports = read(child);
    assert!(
        reports["originals"][0]["receipt"] == first_receipt
            && reports["originals"][1]["receipt"] == second_receipt
    );
    assert_eq!(reports["reports"].as_array().unwrap().len(), 2);
    assert_eq!(reports["originals"].as_array().unwrap().len(), 2);
    println!("\nKAREERO_REPORT_PROGRESS writer retained_pair");
    assert_campaign_email(
        &entries,
        &caller,
        &authority,
        child,
        &reports["posting"],
        Some(campaign_attempt),
    );
    println!("\nKAREERO_REPORT_PROGRESS writer original_email");
    // A real namesake is a distinct selected official occurrence.
    let direct = entries
        .return_to_saved_goal(&caller, child, &authority)
        .unwrap();
    let namesake = entries
        .open_application_history(&caller, direct, namesake_row, &authority)
        .unwrap();
    let other = read(namesake);
    assert_empty_namesake(&first["posting"], &other);
    assert!(
        entries
            .read_original_campaign_email(&caller, child, &authority)
            .is_err()
    );
    assert_campaign_email(
        &entries,
        &caller,
        &authority,
        namesake,
        &other["posting"],
        None,
    );
    println!("\nKAREERO_REPORT_PROGRESS writer sibling_email");
    for original in [&first_request, &second_request] {
        assert_eq!(
            effect(namesake, original, false).unwrap()["kind"],
            "unavailable"
        );
    }
    println!("\nKAREERO_REPORT_PROGRESS writer namesake");
    assert!(
        before == unrelated_report_state(profile, config),
        "unrelated native records changed"
    );
    println!("\nKAREERO_REPORT_PROGRESS writer unrelated");
    OrdinaryReportEvidence {
        goal,
        campaign: row.campaign_id,
        assessment: row.assessment_id,
        namesake_assessment: namesake_row.assessment_id,
        campaign_attempt,
        requests: vec![first_request, second_request],
        receipts: vec![first_receipt, second_receipt],
        unrelated: before,
    }
}

fn assert_empty_namesake(original_posting: &Value, other: &Value) {
    assert_eq!(other["kind"], "available");
    assert_eq!(other["posting"]["goalTitle"], original_posting["goalTitle"]);
    assert_eq!(other["posting"]["title"], original_posting["title"]);
    assert_eq!(
        other["posting"]["organization"],
        original_posting["organization"]
    );
    assert_ne!(other["posting"]["sourceUrl"], original_posting["sourceUrl"]);
    assert_eq!(other["reports"], serde_json::json!([]));
    assert_eq!(other["originals"], serde_json::json!([]));
}

pub(crate) fn read_ordinary_reports(
    profile: &Path,
    config: &Path,
    evidence: &OrdinaryReportEvidence,
) {
    use crate::prior_application_history::ReportRequest;
    let row = ShortlistRow {
        campaign_id: evidence.campaign,
        assessment_id: evidence.assessment,
    };
    let (entries, caller, authority, child) =
        report_entry(profile, config, evidence.goal, row, "reader");
    let projection: Value = serde_json::from_str(
        &entries
            .with_original_history_authority(&caller, child, &authority, read_personal_report)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(projection["kind"], "available");
    assert_eq!(projection["reports"].as_array().unwrap().len(), 2);
    assert_eq!(projection["originals"].as_array().unwrap().len(), 2);
    assert_eq!(evidence.requests.len(), 2);
    assert_eq!(evidence.receipts.len(), 2);
    println!("\nKAREERO_REPORT_PROGRESS reader retained_pair");
    let check = |selected_child, request: &Value| -> Value {
        let request: ReportRequest = serde_json::from_value(request.clone()).unwrap();
        serde_json::from_str(
            &entries
                .with_original_history_authority(
                    &caller,
                    selected_child,
                    &authority,
                    |held, posting, _, selected| {
                        check_personal_report(held, posting, selected, &request)
                    },
                )
                .unwrap(),
        )
        .unwrap()
    };
    for (index, request) in evidence.requests.iter().enumerate() {
        let reply = check(child, request);
        assert_eq!(reply["kind"], "committed_original");
        assert!(reply["requestId"] == request["requestId"]);
        assert_eq!(reply["posting"], projection["posting"]);
        assert!(
            reply == evidence.receipts[index] && projection["originals"][index]["receipt"] == reply
        );
        if index == 0 {
            println!("\nKAREERO_REPORT_PROGRESS reader first_check");
        } else {
            println!("\nKAREERO_REPORT_PROGRESS reader second_check");
        }
    }
    // A competing packet owner must not block reading the personal receipts.
    crate::campaign_document_packet::while_enrolled_packet_is_busy(profile, || {
        assert!(
            entries
                .read_original_campaign_email(&caller, child, &authority)
                .is_err()
        );
        assert!(check(child, &evidence.requests[0]) == evidence.receipts[0]);
    });
    assert_campaign_email(
        &entries,
        &caller,
        &authority,
        child,
        &projection["posting"],
        Some(evidence.campaign_attempt),
    );
    println!("\nKAREERO_REPORT_PROGRESS reader original_email");
    // Select the sibling from the same real goal in this fresh process and
    // establish its own available empty history and refusal of crossed originals.
    let direct = entries
        .return_to_saved_goal(&caller, child, &authority)
        .unwrap();
    assert_ne!(row.assessment_id, evidence.namesake_assessment);
    let namesake = entries
        .open_application_history(
            &caller,
            direct,
            ShortlistRow {
                campaign_id: evidence.campaign,
                assessment_id: evidence.namesake_assessment,
            },
            &authority,
        )
        .unwrap();
    let other: Value = serde_json::from_str(
        &entries
            .with_original_history_authority(&caller, namesake, &authority, read_personal_report)
            .unwrap(),
    )
    .unwrap();
    assert_empty_namesake(&projection["posting"], &other);
    assert!(
        entries
            .read_original_campaign_email(&caller, child, &authority)
            .is_err()
    );
    // No original packet is required for a proved absence on the sibling.
    crate::campaign_document_packet::while_enrolled_packet_is_busy(profile, || {
        assert_campaign_email(
            &entries,
            &caller,
            &authority,
            namesake,
            &other["posting"],
            None,
        );
    });
    println!("\nKAREERO_REPORT_PROGRESS reader sibling_email");
    for request in &evidence.requests {
        assert_eq!(check(namesake, request)["kind"], "unavailable");
    }
    println!("\nKAREERO_REPORT_PROGRESS reader namesake");
    assert!(
        evidence.unrelated == unrelated_report_state(profile, config),
        "other native records changed during the cold read"
    );
    println!("\nKAREERO_REPORT_PROGRESS reader unrelated");
}

#[test]
fn report_changes_accept_only_a_current_child_and_the_original_record() {
    use serde_json::{from_value, json};
    let entry = Uuid::new_v4();
    let identity = json!({"reportId": Uuid::new_v4(), "originalRequestId": Uuid::new_v4()});
    let read = json!({"entry": entry, "identity": identity, "afterRevision": null});
    let offer =
        json!({"entry":entry, "identity":identity, "expectedRevision":1, "action":"correct"});
    assert!(from_value::<ReadChangesInput>(read.clone()).is_ok());
    assert!(from_value::<ChangeOfferInput>(offer.clone()).is_ok());
    for name in ["entry", "identity", "afterRevision"] {
        let mut missing = read.clone();
        missing.as_object_mut().unwrap().remove(name);
        assert!(from_value::<ReadChangesInput>(missing).is_err());
    }
    for bad in [
        json!(0),
        json!(-1),
        json!(1.5),
        json!(9_007_199_254_740_992_i64),
    ] {
        let mut invalid = read.clone();
        invalid["afterRevision"] = bad.clone();
        assert!(from_value::<ReadChangesInput>(invalid).is_err());
        let mut invalid = offer.clone();
        invalid["expectedRevision"] = bad;
        assert!(from_value::<ChangeOfferInput>(invalid).is_err());
    }
    for name in ["reportId", "originalRequestId"] {
        let mut invalid = read.clone();
        invalid["identity"][name] = json!(Uuid::nil());
        assert!(from_value::<ReadChangesInput>(invalid).is_err());
    }
    for name in ["path", "applicant", "posting", "timestamp", "permission"] {
        let mut invalid = offer.clone();
        invalid[name] = json!(true);
        assert!(from_value::<ChangeOfferInput>(invalid).is_err());
    }
    let mut invalid = offer.clone();
    invalid["identity"]["goal"] = json!(Uuid::new_v4());
    assert!(from_value::<ChangeOfferInput>(invalid).is_err());
    let mut invalid = offer;
    invalid["action"] = json!("send");
    assert!(from_value::<ChangeOfferInput>(invalid).is_err());
}

#[test]
fn correction_needs_a_calendar_choice_and_withdrawal_cannot_change_reported_fields() {
    use serde_json::{from_value, json};
    let entry = Uuid::new_v4();
    let request = json!({
        "action":"correct", "requestId":Uuid::new_v4(), "reportId":Uuid::new_v4(),
        "originalRequestId":Uuid::new_v4(), "expectedRevision":1,
        "reportedChannel":"email", "applicationDate":null
    });
    let accepted = |request: &Value| {
        from_value::<ChangeRequestInput>(json!({"entry": entry, "request": request})).is_ok()
    };
    assert!(accepted(&request));
    let mut known = request.clone();
    known["applicationDate"] = json!("2024-02-29");
    assert!(accepted(&known));
    for (name, value) in [
        ("expectedRevision", json!(0)),
        ("expectedRevision", json!(9_007_199_254_740_992_i64)),
        ("applicationDate", json!("2023-02-29")),
        ("reportedChannel", json!("cancel")),
        ("requestId", request["originalRequestId"].clone()),
        ("reportId", json!(Uuid::nil())),
        ("confirmedBy", json!("renderer")),
    ] {
        let mut invalid = request.clone();
        invalid[name] = value;
        assert!(!accepted(&invalid));
    }
    let mut withdraw = request.clone();
    withdraw.as_object_mut().unwrap().remove("applicationDate");
    assert!(!accepted(&withdraw));
    withdraw["action"] = json!("withdraw");
    assert!(!accepted(&withdraw));
    withdraw.as_object_mut().unwrap().remove("reportedChannel");
    assert!(accepted(&withdraw));
    withdraw["applicationDate"] = Value::Null;
    assert!(!accepted(&withdraw));
    for invalid in [
        json!({"entry":Uuid::nil(), "request":request}),
        json!({"entry":entry, "request":request,"posting":{}}),
    ] {
        assert!(from_value::<ChangeRequestInput>(invalid).is_err());
    }
}

mod campaign_email;

// A missing date would otherwise deserialize as None and silently stand in
// for explicit "unknown". Recovery uses only the exact frozen wire request.
#[test]
fn report_recovery_requires_all_original_fields_and_separate_consent() {
    use serde_json::json;
    let known = json!({"entry":Uuid::new_v4(),"saveNumber":3,
        "request":{"requestId":Uuid::new_v4(),"reportedChannel":"email","applicationDate":null}});
    let prepare =
        |input: &Value| serde_json::from_value::<PrepareReportRetryInput>(input.clone()).is_ok();
    let retry = |input: &Value| serde_json::from_value::<RetryReportInput>(input.clone()).is_ok();
    assert!(prepare(&known) && !retry(&known));
    let mut accepted = known.clone();
    accepted["consentId"] = json!(Uuid::new_v4());
    assert!(retry(&accepted) && !prepare(&accepted));
    for field in ["entry", "saveNumber", "request"] {
        let mut missing = known.clone();
        missing.as_object_mut().unwrap().remove(field);
        assert!(!prepare(&missing));
        missing["consentId"] = accepted["consentId"].clone();
        assert!(!retry(&missing));
    }
    for field in ["requestId", "reportedChannel", "applicationDate"] {
        let mut missing = known.clone();
        missing["request"].as_object_mut().unwrap().remove(field);
        assert!(!prepare(&missing));
        missing["consentId"] = accepted["consentId"].clone();
        assert!(!retry(&missing));
    }
    for (field, value) in [
        ("entry", json!(Uuid::nil())),
        ("saveNumber", json!(0)),
        ("saveNumber", json!(9_007_199_254_740_992_i64)),
        ("applicant", json!(Uuid::new_v4())),
        ("posting", json!({})),
        ("saveNumber", json!(1.5)),
    ] {
        let mut malformed = known.clone();
        malformed[field] = value;
        assert!(!prepare(&malformed));
        malformed["consentId"] = accepted["consentId"].clone();
        assert!(!retry(&malformed));
    }
    for (field, value) in [
        ("requestId", json!(Uuid::nil())),
        ("reportedChannel", json!("automatic")),
        ("newFields", json!({})),
        ("applicationDate", json!(false)),
    ] {
        let mut malformed = known.clone();
        malformed["request"][field] = value;
        assert!(!prepare(&malformed));
        malformed["consentId"] = accepted["consentId"].clone();
        assert!(!retry(&malformed));
    }
    for consent in [Value::Null, json!(Uuid::nil()), json!("wrong")] {
        accepted["consentId"] = consent;
        assert!(!retry(&accepted));
    }
}

/// The report store custody of one applicant, presented as another selection.
#[cfg(target_os = "linux")]
struct OtherSelection<'a, 'custody>(&'a report_store::ReportCustody<'custody>);

#[cfg(target_os = "linux")]
impl private_sqlite::PreparedPairCustody for OtherSelection<'_, '_> {
    fn originals_current(&self, at: private_sqlite::PreparedPairUse) -> bool {
        self.0.originals_current(at)
    }
}

#[cfg(target_os = "linux")]
impl ReportWritingNamespace for OtherSelection<'_, '_> {
    fn selection(&self) -> ApplicantSelection {
        ApplicantSelection {
            selection_generation: Uuid::new_v4(),
            ..self.0.selection()
        }
    }
    fn original_profile(&self) -> &File {
        self.0.original_profile()
    }
    fn original_workspace(&self) -> &File {
        self.0.original_workspace()
    }
    fn committed_writing_directory(&self) -> &File {
        self.0.committed_writing_directory()
    }
    fn originals_current_with(
        &self,
        at: private_sqlite::PreparedPairUse,
        own: &dyn Fn() -> bool,
    ) -> bool {
        self.0.originals_current_with(at, own)
    }
    fn admit_content_writes_with(&self, own: &dyn Fn() -> bool) -> bool {
        self.0.admit_content_writes_with(own)
    }
}

/// Create a SQLite journal beside `database` and remove it at once, so that
/// only a watch of the held file can tell.
#[cfg(target_os = "linux")]
fn pass_a_journal_by(profile: &Path, database: &str) -> impl FnOnce() + 'static {
    let journal = profile.join(format!("{database}-journal"));
    move || {
        File::create_new(&journal).unwrap();
        fs::remove_file(&journal).unwrap();
    }
}

/// Each fact which the entry holds for a first report save refuses in the
/// answer during which it changes. The guards are asked directly while the
/// report store is unused, which writes nothing, and then by one first save.
#[cfg(target_os = "linux")]
pub(crate) fn refuse_each_fact_of_a_first_report_save(profile: &Path, config: &Path) {
    use crate::applicant_enrollment_bootstrap::linux::anchor::route_checks::Between;
    use private_sqlite::{PreparedPairCustody, PreparedPairUse::OriginalObjects};
    use std::{cell::Cell, rc::Rc};
    let (goal, [row, _], _) = crate::campaign::save_report_email_occurrences(profile);
    // A changed file ends the held goal for good, so each step opens a new entry.
    let entry = || open_report_entry(profile, config, goal, row, |_| {});
    // Ask with the unused report store of a new entry.
    let ask =
        |ask: &dyn Fn(&report_store::ReportCustody<'_>, &HeldSavedGoal<'_>, &OwnedPosting)| {
            let (entries, caller, authority, child) = entry();
            let asked = Cell::new(false);
            // The entry can refuse to close after a change. Only the guard counts.
            let _ = entries.with_original_history_authority(
                &caller,
                child,
                &authority,
                |held, posting, _, selected| {
                    with_report_owner(selected, WritingAccess::Write, |owner| {
                        report_store::with_existing_scoped(owner, held, |pair, custody| {
                            assert!(pair.is_none(), "the report store was already used");
                            ask(custody, held, posting);
                            asked.set(true);
                            Ok(())
                        })
                    })
                },
            );
            assert!(asked.get(), "the guard was never asked");
        };
    for between in [Between::RouteAndOwnFacts, Between::OwnFactsAndRoute] {
        for database in ["goals.sqlite3", "campaigns.sqlite3"] {
            ask(&|custody, _, _| {
                let current = || custody.originals_current(OriginalObjects);
                assert!(current());
                assert!(
                    route_checks::refuses_a_change(
                        between,
                        pass_a_journal_by(profile, database),
                        current
                    ),
                    "a journal beside {database} was accepted {between:?}"
                );
            });
        }
        // Only the settlement changes. No other fact of the answer moves.
        ask(&|custody, held, posting| {
            let settled = Rc::new(Cell::new(true));
            let at_cut = |_| held.current_between_routes() && settled.get();
            let settlement = ReportSettlementLease::hold(held, posting, &at_cut).unwrap();
            let current = || ask_report_write(custody, &settlement);
            assert!(current());
            let ends = Rc::clone(&settled);
            assert!(
                route_checks::refuses_a_change(between, move || ends.set(false), current),
                "an ended settlement was accepted {between:?}"
            );
        });
    }
    ask(&|custody, held, posting| {
        let at_cut = |_| held.current_between_routes();
        let settlement = ReportSettlementLease::hold(held, posting, &at_cut).unwrap();
        assert!(ask_report_write(custody, &settlement));
        assert!(
            !ask_report_write(&OtherSelection(custody), &settlement),
            "a report of another selection was accepted"
        );
    });
    // The answers of a real first save hold the same facts.
    let (entries, caller, authority, child) = entry();
    let offer: Value = serde_json::from_str(
        &entries
            .with_original_history_authority(&caller, child, &authority, offer_personal_report)
            .unwrap(),
    )
    .unwrap();
    let request: ReportRequest = serde_json::from_value(serde_json::json!({
        "requestId":offer["requestId"],"reportedChannel":"unknown","applicationDate":null,
    }))
    .unwrap();
    let (saved, allowed) = route_checks::answer_to_a_change(
        Between::RouteAndOwnFacts,
        pass_a_journal_by(profile, "goals.sqlite3"),
        || {
            entries.with_original_history_authority(
                &caller,
                child,
                &authority,
                |held, posting, original, selected| {
                    save_personal_report(held, posting, original, selected, &request)
                },
            )
        },
    );
    assert!(!allowed, "a first save went on beside a new goal journal");
    assert!(saved.is_err(), "the refused first save reported an outcome");
}
