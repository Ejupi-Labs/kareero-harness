//! The packet reader is one component of an existing History read. These
//! controls supply a selected synthetic child and an empty report namespace.
//! Neither can authorize an ordinary application response. Each test makes its
//! own store of invented data with today's code.
use super::{FILE, Operation, Receipt};
use crate::{
    assessment_store::{PostingChoice, existing_adopted_choice},
    campaign::prior_application_history::{OwnedPosting, ShortlistRow},
    goal_agent::{
        AgentError,
        campaign_history::{
            OriginalCampaignMail, OriginalCampaignMailScope, with_original_campaign_mail,
        },
    },
    prior_application_history::{
        OriginalAttemptHistorySource, OriginalAttemptRows, OriginalAttemptSummary,
        ReportHistorySource, ReportWritingNamespace, SelectedOriginalAttempts, UseOriginalAttempts,
        UseReportStore, read_application_history_page,
    },
    saved_goal_entries::{
        ApplicantSelection, HeldSavedGoal, Unavailable, with_fixture_history_child,
    },
    vacancies::GetInput,
    vacancy_assessment::Selection,
    vacancy_store::VacancyStore,
};
use private_sqlite::{PreparedPairCustody, PreparedPairUse};
use rusqlite::{Connection, ErrorCode, OpenFlags};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    time::Duration,
};
use uuid::Uuid;

const HISTORY: &str = "goal-agent.sqlite3";
const VACANCIES: &str = "goal-vacancies.sqlite3";
const FIXTURE: &str = "KAREERO_SYNTHETIC_CAMPAIGN_HISTORY";

fn root() -> PathBuf {
    PathBuf::from(std::env::var_os(FIXTURE).expect("a private copy of the passive fixture"))
}

fn input(name: &str) -> Value {
    serde_json::from_slice(&fs::read(root().join("inputs").join(name)).unwrap()).unwrap()
}

/// A history never waits for the lock on the packet store, and the lock belongs
/// to the whole test program, where other tests take it. Each of these tests
/// therefore runs alone in a new process, on a store which it makes there.
/// True means that it has passed in that process.
fn ran_apart() -> bool {
    if std::env::var_os(FIXTURE).is_some() {
        make_saved_store(&root());
        return false;
    }
    let folder = tempfile::tempdir().unwrap();
    // The test program names each test's thread after the test.
    let name = std::thread::current().name().unwrap().to_owned();
    let run = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--nocapture", "--test-threads=1"])
        .env(FIXTURE, folder.path())
        .output()
        .unwrap();
    // Only the places where it stopped are repeated, never a value.
    let stopped: Vec<_> = String::from_utf8_lossy(&run.stderr)
        .lines()
        .filter(|line| line.contains("panicked at"))
        .map(str::to_owned)
        .collect();
    assert!(
        run.status.success() && String::from_utf8_lossy(&run.stdout).contains("1 passed"),
        "the test did not pass in its own process: {stopped:?}"
    );
    true
}

/// Each posting of a workspace as its saved vacancy and shortlist row give it.
fn occurrences(profile: &Path, goal: Uuid, rows: &[ShortlistRow; 2]) -> Vec<Value> {
    let goal = goal.to_string();
    let vacancies = VacancyStore::new(profile);
    let choices: Vec<_> = vacancies
        .list(&goal)
        .unwrap()
        .into_iter()
        .flat_map(|saved| {
            let input = GetInput {
                goal_id: goal.clone(),
                vacancy_id: saved.vacancy_id,
            };
            crate::assessment_store::choices(profile, input).unwrap()
        })
        .collect();
    rows.iter()
        .zip(["42", "43"])
        .map(|(row, posting)| {
            let choice = choices
                .iter()
                .find(|choice| {
                    let official = choice.source.official_source.as_ref();
                    official.is_some_and(|source| source.posting_id == posting)
                })
                .unwrap();
            let vacancy = vacancies
                .get(&goal, &choice.selection.vacancy_id)
                .unwrap()
                .unwrap();
            json!({
                "candidate": {"assessmentId": row.assessment_id, "campaignId": row.campaign_id},
                "selection": choice.selection,
                "source": choice.source.official_source,
                "sourceUrl": vacancy.lead.job_url,
            })
        })
        .collect()
}

/// Two workspaces of invented people. The first holds two postings of the same
/// title, a saved packet for the first of them and an email claimed but not
/// confirmed. The second holds two postings and nothing was sent from it.
fn make_saved_store(root: &Path) {
    let folder = |path: &Path| {
        fs::create_dir(path).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    };
    let profiles = root.join("profiles");
    let (matched, unavailable) = (profiles.join("matched"), profiles.join("unavailable"));
    folder(&profiles);
    for profile in [&matched, &unavailable] {
        folder(profile);
        folder(&profile.join("writing"));
    }
    folder(&root.join("inputs"));
    folder(&root.join("scratch"));
    let (goal, rows, attempt) = crate::campaign::save_report_email_occurrences(&matched);
    let (other_goal, other_rows) = crate::campaign::save_personal_report_occurrences(&unavailable);
    copy_fixture_profile(&matched, &profiles.join("namesake"));

    let applications =
        crate::goal_agent::tests::saved_mail_applications(&matched, &goal.to_string());
    let original = applications[0].clone();
    assert!(original["attemptId"] == json!(attempt), "another attempt");
    let operation: Operation =
        serde_json::from_value(original["review"]["campaignMail"]["packet"]["operation"].clone())
            .unwrap();
    let receipt = super::check(&matched, &operation).unwrap().unwrap();
    let (first, second) = (Uuid::new_v4(), Uuid::new_v4());
    for (name, value) in [
        (
            "saved-official-occurrences.json",
            json!({
                "first": {"owner": first, "goal": goal,
                          "occurrences": occurrences(&matched, goal, &rows)},
                "second": {"owner": second, "goal": other_goal,
                           "occurrences": occurrences(&unavailable, other_goal, &other_rows)},
            }),
        ),
        (
            "synthetic-workspace-owners.json",
            json!({"first": first, "second": second}),
        ),
        ("terminal.json", original.clone()),
        ("original-saved-packet.json", json!(receipt)),
        (
            "cold-original-readback.json",
            json!({"packet": receipt, "applications": [original]}),
        ),
    ] {
        fs::write(root.join("inputs").join(name), value.to_string()).unwrap();
    }
}

fn prior_unavailable() -> AgentError {
    AgentError {
        code: "store_unavailable",
        revision: None,
        letter_version: None,
        application_id: None,
    }
}

struct EmptyReports {
    profile: File,
    directory: File,
    applicant: ApplicantSelection,
}
impl PreparedPairCustody for EmptyReports {
    fn originals_current(&self, _: PreparedPairUse) -> bool {
        true
    }
}
impl ReportWritingNamespace for EmptyReports {
    fn original_profile(&self) -> &File {
        &self.profile
    }
    fn selection(&self) -> ApplicantSelection {
        self.applicant
    }
    fn original_workspace(&self) -> &File {
        &self.profile
    }
    fn committed_writing_directory(&self) -> &File {
        &self.directory
    }
    fn originals_current_with(&self, at: PreparedPairUse, own: &dyn Fn() -> bool) -> bool {
        self.originals_current(at) && own()
    }
    fn admit_content_writes_with(&self, own: &dyn Fn() -> bool) -> bool {
        own() && self.admit_content_writes() && own()
    }
}
impl ReportHistorySource for EmptyReports {
    fn with_existing_report_store(
        &self,
        held: &HeldSavedGoal<'_>,
        _: &OwnedPosting,
        use_source: UseReportStore<'_>,
    ) -> Result<(), Unavailable> {
        held.check_current()?;
        use_source(None, self, &|| held.check_current())?;
        held.check_current()
    }
}

// Use a fresh process for the exclusive lock. A reservation alone would
// coexist with a read transaction. No data is updated in either process.
fn peer(path: &Path, mode: &str) -> Command {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args([
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
            "campaign_document_packet::original_history_tests::exclusive_lock_peer",
        ])
        .env("KAREERO_SYNTHETIC_CAMPAIGN_LEAF", path)
        .env("KAREERO_SYNTHETIC_CAMPAIGN_PEER", mode);
    child
}

#[test]
#[ignore = "runs only as a child against the nominated synthetic store"]
fn exclusive_lock_peer() {
    let path = PathBuf::from(std::env::var_os("KAREERO_SYNTHETIC_CAMPAIGN_LEAF").unwrap());
    assert!(path.starts_with(root()));
    assert!(matches!(
        path.file_name().unwrap().to_str().unwrap(),
        FILE | HISTORY | VACANCIES
    ));
    let mode = std::env::var("KAREERO_SYNTHETIC_CAMPAIGN_PEER").unwrap();
    let db = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .unwrap();
    db.busy_timeout(Duration::ZERO).unwrap();
    let result = db.execute_batch("BEGIN EXCLUSIVE");
    match mode.as_str() {
        "blocked" => assert_eq!(
            result.unwrap_err().sqlite_error_code(),
            Some(ErrorCode::DatabaseBusy)
        ),
        "released" | "hold" => {
            result.unwrap();
            if mode == "hold" {
                println!("exclusive reader control ready");
                std::io::stdout().flush().unwrap();
                let mut line = String::new();
                std::io::stdin().read_line(&mut line).unwrap();
            }
            db.execute_batch("ROLLBACK").unwrap();
        }
        _ => panic!("unknown fixture control"),
    }
    db.close().unwrap();
    println!("confirmed {mode}");
}
fn exclusive(path: &Path, mode: &str) {
    let run = peer(path, mode).output().unwrap();
    let out = String::from_utf8_lossy(&run.stdout);
    assert!(
        run.status.success() && out.contains(&format!("confirmed {mode}")),
        "exclusive {mode} on {:?}: {out} {}",
        path.file_name(),
        String::from_utf8_lossy(&run.stderr)
    );
}
fn with_exclusive<T>(path: &Path, run: impl FnOnce() -> T) -> T {
    with_held_peer(peer(path, "hold"), run)
}

/// Borrow the same independent lock control on the current disposable
/// enrollment. Never change the fixture root in the parent process.
pub(crate) fn while_enrolled_packet_is_busy<T>(profile: &Path, run: impl FnOnce() -> T) -> T {
    let account = PathBuf::from(std::env::var_os("KAREERO_ACCOUNT_REVIEW_CASE").unwrap());
    assert!(account.join("owned-test-case").is_file());
    assert_eq!(profile, account.join("data/com.ejupilabs.kareero"));
    let mut process = peer(&profile.join(FILE), "hold");
    process.env(FIXTURE, profile);
    with_held_peer(process, run)
}

fn with_held_peer<T>(mut process: Command, run: impl FnOnce() -> T) -> T {
    let mut child = process
        .stdout(Stdio::piped())
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut ready = String::new();
    while !ready.contains("exclusive reader control ready") {
        assert_ne!(reader.read_line(&mut ready).unwrap(), 0)
    }
    let result = run();
    writeln!(child.stdin.take().unwrap(), "release").unwrap();
    assert!(child.wait().unwrap().success());
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Matched,
    Namesake,
    Absent,
    CheckLocks,
    Replaced,
    Restored,
    HistoryMoved,
    Revoke,
    DifferentApplicant,
    DifferentGoal,
    DifferentVacancy,
    NoIndex,
    DifferentRevision,
    DifferentOperation,
    DifferentDigest,
    NoLoan,
    MissingPacket,
    Reviewed,
    WrongScope,
    Oversize,
    Busy,
    PacketOwner,
}
struct ControlledHistory<'a> {
    case: Case,
    choice: PostingChoice,
    owner: ApplicantSelection,
    active: &'a AtomicBool,
    packet: Receipt,
    requested: AtomicUsize,
    published: AtomicBool,
    verified: AtomicUsize,
}
impl OriginalAttemptHistorySource for ControlledHistory<'_> {
    fn with_original_attempts(
        &self,
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
        publish: UseOriginalAttempts<'_>,
    ) -> Result<(), Unavailable> {
        let selection = &self.choice.selection;
        let current = || {
            held.check_current().is_ok()
                && held.applicant == self.owner
                && held.goal.id == selection.goal_id
        };
        let scope = OriginalCampaignMailScope {
            assessment_id: posting.assessment_id,
            binding: &posting.binding,
            version: &posting.version,
            selection,
        };
        with_original_campaign_mail(
            held.profile,
            scope,
            current,
            |operation, read| {
                self.requested.fetch_add(1, SeqCst);
                assert_eq!(operation, &self.packet.operation);
                if self.case == Case::NoLoan {
                    return Ok(());
                }
                let mut selected = operation.clone();
                if self.case == Case::DifferentOperation {
                    selected.packet_version_id = Uuid::new_v4()
                }
                if self.case == Case::DifferentDigest {
                    selected.review_digest = "0".repeat(64)
                }
                super::original_history::with_original_campaign_packet(
                    held,
                    posting,
                    &self.choice,
                    &selected,
                    Box::new(|packet, check| {
                        assert_eq!(packet, &self.packet);
                        check()?;
                        read(packet, check)
                    }),
                )
            },
            |attempt, verify| {
                let rows = match attempt {
                    OriginalCampaignMail::Uncertain { reference, preview } => {
                        OriginalAttemptRows::Matched(vec![OriginalAttemptSummary {
                            reference,
                            preview,
                            outcome: "uncertain".to_owned(),
                            receipt: None,
                        }])
                    }
                    OriginalCampaignMail::ProvedEmpty => OriginalAttemptRows::ProvedEmpty,
                    OriginalCampaignMail::Accepted { .. } => return Err(prior_unavailable()),
                };
                let selected = SelectedOriginalAttempts::from_original(held, posting, rows)
                    .map_err(|_| prior_unavailable())?;
                let joined = || {
                    verify().map_err(|_| Unavailable)?;
                    if self.verified.fetch_add(1, SeqCst) == 1 && self.case == Case::CheckLocks {
                        exclusive(&held.profile.join(HISTORY), "blocked");
                        exclusive(&held.profile.join(FILE), "blocked");
                    }
                    held.check_current()
                };
                // The real serializer calls this before reading reports, before
                // JSON construction and after constructing that exact body.
                publish(selected, &joined).map_err(|_| prior_unavailable())?;
                self.published.store(true, SeqCst);
                match self.case {
                    Case::CheckLocks => {
                        exclusive(&held.profile.join(HISTORY), "blocked");
                        exclusive(&held.profile.join(FILE), "blocked");
                    }
                    Case::Revoke => self.active.store(false, SeqCst),
                    Case::Replaced | Case::Restored | Case::HistoryMoved => {
                        let leaf = if self.case == Case::HistoryMoved {
                            HISTORY
                        } else {
                            FILE
                        };
                        let file = held.profile.join(leaf);
                        let earlier = held.profile.join("earlier");
                        let other = held.profile.join("substitute");
                        fs::rename(&file, &earlier).unwrap();
                        fs::rename(&other, &file).unwrap();
                        if self.case != Case::Replaced {
                            fs::rename(&file, &other).unwrap();
                            fs::rename(&earlier, &file).unwrap();
                        }
                    }
                    _ => (),
                }
                Ok(())
            },
        )
        .map_err(|_| Unavailable)
    }
}

fn copy_fixture_profile(source: &Path, destination: &Path) {
    fs::create_dir(destination).unwrap();
    fs::set_permissions(destination, fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir(destination.join("writing")).unwrap();
    for name in [
        FILE,
        HISTORY,
        "campaigns.sqlite3",
        "goal-vacancies.sqlite3",
        "goals.sqlite3",
    ] {
        let mut original = File::options()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(source.join(name))
            .unwrap();
        assert!(original.metadata().unwrap().is_file());
        let mut copy = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(destination.join(name))
            .unwrap();
        std::io::copy(&mut original, &mut copy).unwrap();
    }
}

fn copy_for_change(source: &Path, destination: &Path, case: Case) {
    copy_fixture_profile(source, destination);
    let packet = destination.join(FILE);
    match case {
        Case::HistoryMoved | Case::Restored | Case::Replaced => {
            let name = if case == Case::HistoryMoved {
                HISTORY
            } else {
                FILE
            };
            fs::copy(destination.join(name), destination.join("substitute")).unwrap();
        }
        Case::MissingPacket => fs::remove_file(packet).unwrap(),
        Case::Reviewed | Case::WrongScope | Case::Oversize => {
            let db = Connection::open_with_flags(
                packet,
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
            .unwrap();
            let sql = match case {
                Case::Reviewed => "UPDATE packet_selections SET state='reviewed'",
                Case::WrongScope => "UPDATE packet_selections SET goal='different'",
                Case::Oversize => {
                    "UPDATE packet_selections SET record=record||printf('%*s',262145,'')"
                }
                _ => unreachable!(),
            };
            assert_eq!(db.execute(sql, []).unwrap(), 1);
            db.close().unwrap();
        }
        _ => unreachable!(),
    }
}

fn probe(case: Case) {
    read_fixture(case, None)
}

fn read_fixture(case: Case, restored_profile: Option<&Path>) {
    let source = input("saved-official-occurrences.json");
    let owners = input("synthetic-workspace-owners.json");
    let original = input("terminal.json");
    let receipt = input("original-saved-packet.json");
    let cold = input("cold-original-readback.json");
    assert_eq!(cold["packet"], receipt);
    assert_eq!(cold["applications"], json!([original]));
    assert_eq!(original["status"], "uncertain");
    assert!(original["receipt"].is_null());
    let (owner, occurrence, path) = match case {
        Case::Namesake => ("first", 1, "namesake"),
        Case::Absent => ("second", 0, "unavailable"),
        _ => ("first", 0, "matched"),
    };
    let applicant = &source[owner];
    let evidence = &applicant["occurrences"][occurrence];
    let selection: Selection = serde_json::from_value(evidence["selection"].clone()).unwrap();
    let mut profile = restored_profile
        .map(Path::to_owned)
        .unwrap_or_else(|| root().join("profiles").join(path));
    let mut choice = existing_adopted_choice(&profile, &selection).unwrap();
    assert_eq!(choice.selection, selection);
    assert_eq!(json!(choice.source.official_source), evidence["source"]);
    assert_eq!(selection.posting_index, Some(0));
    // Only separate disposable copies are changed by the refusal controls.
    let scratch = tempfile::tempdir_in(root().join("scratch")).unwrap();
    if matches!(
        case,
        Case::Replaced | Case::MissingPacket | Case::Reviewed | Case::WrongScope | Case::Oversize
    ) {
        let copy = scratch.path().join("subject");
        copy_for_change(&profile, &copy, case);
        profile = copy;
    }
    match case {
        Case::DifferentGoal => choice.selection.goal_id = Uuid::new_v4().to_string(),
        Case::DifferentVacancy => choice.selection.vacancy_id = "a".repeat(64),
        Case::DifferentRevision => choice.selection.revision = "b".repeat(64),
        Case::NoIndex => choice.selection.posting_index = None,
        _ => (),
    }
    let run = || {
        let entered = AtomicBool::new(false);
        let result = with_fixture_history_child(
            &profile,
            applicant,
            occurrence,
            |held, posting, child, active| {
                entered.store(true, SeqCst);
                held.check_current().unwrap();
                assert_eq!(held.profile, profile);
                assert_eq!(json!(held.applicant.applicant_id), owners[owner]);
                assert_eq!(
                    json!(posting.assessment_id),
                    evidence["candidate"]["assessmentId"]
                );
                assert_eq!(json!(posting.binding.goal_id), applicant["goal"]);
                assert_eq!(posting.version.title, original["review"]["vacancyTitle"]);
                let reports = EmptyReports {
                    profile: File::open(&profile).unwrap(),
                    directory: File::open(profile.join("writing")).unwrap(),
                    applicant: held.applicant,
                };
                let mut selected = held.applicant;
                if case == Case::DifferentApplicant {
                    selected.applicant_id = Uuid::new_v4()
                }
                let attempts = ControlledHistory {
                    case,
                    choice,
                    owner: selected,
                    active,
                    packet: serde_json::from_value(receipt.clone()).unwrap(),
                    requested: AtomicUsize::new(0),
                    published: AtomicBool::new(false),
                    verified: AtomicUsize::new(0),
                };
                let page = read_application_history_page(
                    held,
                    posting,
                    &child.pages,
                    None,
                    &reports,
                    &attempts,
                );
                let requested = attempts.requested.load(SeqCst);
                let published = attempts.published.load(SeqCst);
                let verified = attempts.verified.load(SeqCst);
                println!(
                    "{case:?}, packet requests {requested}, serialized {published}, History checks {verified}, released {}",
                    page.is_ok()
                );
                if published {
                    assert!(verified >= 3)
                }
                if matches!(
                    case,
                    Case::Namesake | Case::Absent | Case::DifferentGoal | Case::DifferentApplicant
                ) {
                    assert_eq!(requested, 0)
                } else if case != Case::DifferentVacancy {
                    assert_eq!(requested, 1)
                }
                if matches!(case, Case::Matched | Case::CheckLocks | Case::Namesake) {
                    let value: Value = serde_json::from_str(page.as_ref().unwrap()).unwrap();
                    assert_eq!(value["posting"], json!(posting.reference(held.goal)));
                    assert_eq!(value["reports"], json!([]));
                    assert!(value["continuation"].is_null());
                    let expected = if case == Case::Namesake {
                        json!([])
                    } else {
                        json!([{
                            "reference":original["attemptId"],"preview":original["review"]["vacancyTitle"],"outcome":"uncertain","receipt":null,
                        }])
                    };
                    assert_eq!(value["attempts"], expected);
                    println!("released {value}");
                } else {
                    assert!(
                        page.is_err(),
                        "a disputed {case:?} response reached the caller"
                    );
                    assert_eq!(
                        published,
                        matches!(
                            case,
                            Case::Replaced | Case::Restored | Case::HistoryMoved | Case::Revoke
                        )
                    );
                }
            },
        );
        assert!(entered.load(SeqCst));
        if case != Case::Revoke {
            result.unwrap()
        }
    };
    if matches!(case, Case::Busy | Case::Namesake) {
        with_exclusive(&profile.join(FILE), run)
    } else {
        run()
    }
    if matches!(case, Case::CheckLocks | Case::Busy | Case::Namesake) {
        exclusive(&profile.join(FILE), "released");
        exclusive(&profile.join(HISTORY), "released");
    }
    if case == Case::Absent {
        assert!(!profile.join(FILE).exists() && !profile.join(HISTORY).exists())
    }
}

#[test]
fn keeps_both_originals_through_page_serialization() {
    if ran_apart() {
        return;
    }
    probe(Case::CheckLocks)
}

#[test]
fn a_packet_replaced_after_serialization_withholds_the_prepared_page() {
    if ran_apart() {
        return;
    }
    probe(Case::Replaced)
}

#[test]
fn restoring_the_original_name_does_not_revalidate_that_read() {
    if ran_apart() {
        return;
    }
    for case in [Case::Restored, Case::HistoryMoved] {
        let scratch = tempfile::tempdir_in(root().join("scratch")).unwrap();
        let profile = scratch.path().join("subject");
        copy_for_change(&root().join("profiles/matched"), &profile, case);

        // A path-only reference keeps the original inode identifiable across
        // both attempts without opening a second readable SQLite handle.
        let originals = [HISTORY, FILE].map(|leaf| {
            let path = profile.join(leaf);
            let held = File::options()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
                .open(&path)
                .unwrap();
            let bytes = fs::read(&path).unwrap();
            (path, held, bytes)
        });
        for attempt in [case, Case::Matched] {
            read_fixture(attempt, Some(&profile));
            for (path, held, bytes) in &originals {
                let prior = held.metadata().unwrap();
                let now = fs::metadata(path).unwrap();
                assert_eq!((prior.dev(), prior.ino()), (now.dev(), now.ino()));
                assert_eq!(&fs::read(path).unwrap(), bytes);
            }
            println!("{case:?}, {attempt:?} retained both original files");
        }
    }
}

#[test]
fn only_the_exact_matched_posting_requires_a_saved_packet() {
    if ran_apart() {
        return;
    }
    for case in [
        Case::Matched,
        Case::Namesake,
        Case::Absent,
        Case::Busy,
        Case::Matched,
    ] {
        probe(case)
    }
}

#[test]
fn refuses_inconsistent_selection_and_incomplete_originals() {
    if ran_apart() {
        return;
    }
    for case in [
        Case::DifferentApplicant,
        Case::DifferentGoal,
        Case::DifferentVacancy,
        Case::DifferentRevision,
        Case::NoIndex,
        Case::DifferentOperation,
        Case::DifferentDigest,
        Case::NoLoan,
        Case::MissingPacket,
        Case::WrongScope,
        Case::Oversize,
        Case::Revoke,
        Case::Matched,
    ] {
        probe(case)
    }
}

#[test]
fn incomplete_campaign_settlement_cannot_publish_an_accepted_receipt() {
    if ran_apart() {
        return;
    }
    let source = input("saved-official-occurrences.json");
    let applicant = &source["first"];
    let original = input("terminal.json");
    assert_eq!(original["status"], "uncertain");
    assert!(original["receipt"].is_null());
    let attempt = original["attemptId"].as_str().unwrap();
    let goal = applicant["goal"].as_str().unwrap();
    let source_profile = root().join("profiles/matched");
    let original_files = [HISTORY, FILE].map(|leaf| fs::read(source_profile.join(leaf)).unwrap());
    let require_uncertain = |profile: &Path| {
        with_fixture_history_child(profile, applicant, 0, |held, posting, _, _| {
            super::original_history::with_saved_campaign_mail(held, posting, |mail, current| {
                let OriginalCampaignMail::Uncertain { reference, .. } = mail else {
                    panic!("the unchanged original was not uncertain");
                };
                assert_eq!(reference, attempt);
                current()
            })
        })
        .unwrap()
        .unwrap();
    };
    require_uncertain(&source_profile);
    let receipt = |id: &str, reference: &str, settled: &str| json!({"attemptId":id,"providerRef":reference,"settledAt":settled});
    let recorded = "2026-02-01T10:34:27.431Z";
    let valid = receipt(attempt, "synthetic-provider-reference", recorded);
    let mark_settled = "UPDATE submission_sources SET settled=1 WHERE attempt=?1";
    let cases = [
        ("missing receipt", "sent", Value::Null, Some(mark_settled)),
        (
            "wrong attempt",
            "sent",
            receipt(
                &Uuid::new_v4().to_string(),
                "synthetic-provider-reference",
                recorded,
            ),
            Some(mark_settled),
        ),
        (
            "space-padded reference",
            "sent",
            receipt(attempt, " padded ", recorded),
            Some(mark_settled),
        ),
        (
            "oversized reference",
            "sent",
            receipt(attempt, &"x".repeat(257), recorded),
            Some(mark_settled),
        ),
        (
            "invalid timestamp",
            "sent",
            receipt(attempt, "synthetic-provider-reference", "yesterday"),
            Some(mark_settled),
        ),
        (
            "non-UTC timestamp",
            "sent",
            receipt(
                attempt,
                "synthetic-provider-reference",
                "2026-02-01T11:34:27.431+01:00",
            ),
            Some(mark_settled),
        ),
        (
            "uncertain with a receipt",
            "uncertain",
            valid.clone(),
            Some(mark_settled),
        ),
        ("unsettled reservation", "sent", valid.clone(), None),
        (
            "missing reservation",
            "sent",
            valid.clone(),
            Some("DELETE FROM submission_sources WHERE attempt=?1"),
        ),
        (
            "wrong reservation URL",
            "sent",
            valid.clone(),
            Some(
                "UPDATE submission_sources SET settled=1,url_key=printf('%064d',0) WHERE attempt=?1",
            ),
        ),
    ];
    for (name, status, receipt, reservation) in cases {
        let scratch = tempfile::tempdir_in(root().join("scratch")).unwrap();
        let profile = scratch.path().join("subject");
        copy_fixture_profile(&source_profile, &profile);
        require_uncertain(&profile);
        let path = profile.join(HISTORY);
        let db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .unwrap();
        assert_eq!(
            db.execute(
                "UPDATE sessions SET state=json_set(state,'$.applications[0].status',?1,'$.applications[0].receipt',json(?2)) WHERE goal_id=?3",
                rusqlite::params![status, receipt.to_string(), goal],
            )
            .unwrap(),
            1
        );
        if let Some(sql) = reservation {
            assert_eq!(db.execute(sql, [attempt]).unwrap(), 1);
        }
        db.close().unwrap();
        let before = fs::read(&path).unwrap();
        let result = with_fixture_history_child(&profile, applicant, 0, |held, posting, _, _| {
            super::original_history::with_saved_campaign_mail(held, posting, |_, _| {
                panic!("a disputed {name} reached the Campaign mail publisher")
            })
        })
        .unwrap();
        assert!(result.is_err(), "a disputed {name} was available");
        assert!(fs::read(&path).unwrap() == before);
    }
    require_uncertain(&source_profile);
    for (leaf, before) in [HISTORY, FILE].into_iter().zip(original_files) {
        assert!(fs::read(source_profile.join(leaf)).unwrap() == before);
    }
}

#[test]
fn the_packet_owner_cannot_make_history_wait() {
    if ran_apart() {
        return;
    }
    // The test thread can never deadlock on the earlier blocking lock.
    // Success requires returning while the ordinary guard is still held.
    let (ready, started) = std::sync::mpsc::channel();
    let (finished, release) = std::sync::mpsc::channel();
    std::thread::scope(|scope| {
        let owner = scope.spawn(move || {
            let _guard = super::store(&root().join("profiles/matched"), false)
                .unwrap()
                .unwrap();
            ready.send(()).unwrap();
            release.recv_timeout(Duration::from_secs(3))
        });
        started.recv().unwrap();
        probe(Case::PacketOwner);
        finished.send(()).unwrap();
        owner.join().unwrap().unwrap();
    });
    probe(Case::Matched)
}

#[test]
fn a_reviewed_packet_is_never_lent_as_saved() {
    if ran_apart() {
        return;
    }
    probe(Case::Reviewed)
}

// Keep the supplied-selection comparison above separate. Here the applicant
// and report namespace remain controls, but the choice must survive the page.
mod saved_vacancy {
    use super::*;
    use crate::vacancy_store::original_history::with_saved_choice;

    #[derive(Debug, Copy, Clone, PartialEq, Eq)]
    enum Visit {
        Original,
        Sibling,
        OtherWorkspace,
        Locked,
        DuringPage,
        ReversedMove,
        LostOwner,
        EarlyWithdrawal,
        Expired,
        Missing,
        Changed,
        DifferentSource,
        DifferentGoal,
        DifferentVacancy,
        DifferentVerification,
        DifferentTime,
        DifferentTitle,
        NoLead,
        SecondLead,
        MissingPrevious,
        WrongPrevious,
        LaterPrevious,
        NoRow,
        WrongSchema,
        AtLimit,
        TooLarge,
    }

    struct Attempts<'a> {
        visit: Visit,
        active: &'a AtomicBool,
        staged: AtomicBool,
    }

    impl OriginalAttemptHistorySource for Attempts<'_> {
        fn with_original_attempts(
            &self,
            held: &HeldSavedGoal<'_>,
            posting: &OwnedPosting,
            publish: UseOriginalAttempts<'_>,
        ) -> Result<(), Unavailable> {
            let path = held.profile.join(VACANCIES);
            if self.visit == Visit::EarlyWithdrawal {
                self.active.store(false, SeqCst);
            }
            super::super::original_history::with_saved_campaign_mail(
                held,
                posting,
                |observation, original| {
                    let rows = match observation {
                        OriginalCampaignMail::Uncertain { reference, preview } => {
                            OriginalAttemptRows::Matched(vec![OriginalAttemptSummary {
                                reference,
                                preview,
                                outcome: "uncertain".to_owned(),
                                receipt: None,
                            }])
                        }
                        OriginalCampaignMail::ProvedEmpty => OriginalAttemptRows::ProvedEmpty,
                        OriginalCampaignMail::Accepted { .. } => return Err(Unavailable),
                    };
                    let rows = SelectedOriginalAttempts::from_original(held, posting, rows)?;
                    let check = || {
                        original()?;
                        if self.visit == Visit::DuringPage {
                            exclusive(&path, "blocked");
                            exclusive(&held.profile.join(HISTORY), "blocked");
                            exclusive(&held.profile.join(FILE), "blocked");
                        }
                        Ok(())
                    };
                    publish(rows, &check)?;
                    assert!(!self.staged.swap(true, SeqCst));
                    match self.visit {
                        Visit::ReversedMove => {
                            let earlier = held.profile.join("prior");
                            let temporary = held.profile.join("alternate");
                            fs::rename(&path, &earlier).unwrap();
                            fs::rename(&temporary, &path).unwrap();
                            fs::rename(&path, &temporary).unwrap();
                            fs::rename(&earlier, &path).unwrap();
                        }
                        Visit::DuringPage => exclusive(&path, "blocked"),
                        Visit::LostOwner => self.active.store(false, SeqCst),
                        _ => {}
                    }
                    Ok(())
                },
            )
        }
    }

    #[derive(Debug, Clone, Copy)]
    enum Earlier<'a> {
        Detail(&'static str, Option<&'a str>),
        Time(&'a str),
        RelativeSeconds(i64),
        SourceTime(&'static str),
        Url(&'a str),
    }

    fn change(profile: &Path, visit: Visit, vacancy: &str, prior: Option<Earlier<'_>>) {
        let visit = if prior.is_some() {
            assert_eq!(visit, Visit::Sibling);
            Visit::Changed
        } else {
            visit
        };
        let path = profile.join(VACANCIES);
        match visit {
            Visit::Missing => return fs::remove_file(path).unwrap(),
            Visit::ReversedMove => {
                fs::copy(path, profile.join("alternate")).unwrap();
                return;
            }
            Visit::Original
            | Visit::Sibling
            | Visit::OtherWorkspace
            | Visit::Locked
            | Visit::DuringPage
            | Visit::EarlyWithdrawal
            | Visit::Expired
            | Visit::LostOwner => return,
            _ => {}
        }
        let db = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .unwrap();
        let raw: String = db
            .query_row(
                "SELECT record FROM vacancies WHERE vacancy_id=?1",
                [vacancy],
                |row| row.get(0),
            )
            .unwrap();
        let mut row: Value = serde_json::from_str(&raw).unwrap();
        match visit {
            Visit::Changed | Visit::WrongPrevious | Visit::LaterPrevious => {
                let mut lead = row["lead"].clone();
                let relative;
                let at = if let Some(Earlier::RelativeSeconds(seconds)) = prior {
                    use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};
                    let now = OffsetDateTime::parse(row["observedAt"].as_str().unwrap(), &Rfc3339)
                        .unwrap();
                    relative = (now + Duration::seconds(seconds)).format(&Rfc3339).unwrap();
                    &relative
                } else if let Some(Earlier::Time(at)) = prior {
                    at
                } else if visit == Visit::LaterPrevious {
                    "2200-01-01T00:00:00Z"
                } else {
                    "2024-01-01T00:00:00Z"
                };
                lead["title"] = json!("Earlier bakery opening");
                if visit == Visit::WrongPrevious {
                    lead["sources"][0]["postingId"] = json!("43");
                }
                for name in ["observedOpenAt", "verifiedOpenAt", "lastSeenAt"] {
                    lead["sources"][0][name] = json!(at);
                }
                match prior {
                    Some(Earlier::Detail(field, Some(value))) => lead[field] = json!(value),
                    Some(Earlier::Detail(field, None)) => {
                        lead.as_object_mut().unwrap().remove(field);
                    }
                    Some(Earlier::SourceTime(field)) => {
                        lead["sources"][0][field] = json!("2024-01-01T00:00:01Z");
                    }
                    Some(Earlier::Url(url)) => {
                        lead["jobUrl"] = json!(url);
                        lead["sources"][0]["sourceUrl"] = json!(url);
                    }
                    Some(Earlier::Time(_) | Earlier::RelativeSeconds(_)) | None => {}
                }
                row["previousObservation"] = json!({"lead":lead, "observedAt":at});
                row["state"] = json!("changed");
            }
            Visit::DifferentSource => row["lead"]["sources"][0]["postingId"] = json!("43"),
            Visit::DifferentGoal => row["goalId"] = json!(Uuid::new_v4()),
            Visit::DifferentVacancy => row["vacancyId"] = json!("8".repeat(64)),
            Visit::DifferentVerification => {
                row["officialSource"]["verificationId"] = json!(Uuid::new_v4())
            }
            Visit::DifferentTime => row["lastCheckedAt"] = json!("2024-01-01T00:00:00Z"),
            Visit::DifferentTitle => row["lead"]["title"] = json!("Different opening"),
            Visit::NoLead => row["lead"]["sources"] = json!([]),
            Visit::SecondLead => {
                let source = row["lead"]["sources"][0].clone();
                row["lead"]["sources"] = json!([source, source]);
            }
            Visit::MissingPrevious => row["state"] = json!("changed"),
            Visit::NoRow => {
                assert_eq!(
                    db.execute("DELETE FROM vacancies WHERE vacancy_id=?1", [vacancy])
                        .unwrap(),
                    1
                );
                return db.close().unwrap();
            }
            Visit::WrongSchema => {
                db.pragma_update(None, "user_version", 4).unwrap();
                return db.close().unwrap();
            }
            Visit::TooLarge | Visit::AtLimit => {}
            _ => unreachable!(),
        }
        let mut bytes = row.to_string();
        if matches!(visit, Visit::TooLarge | Visit::AtLimit) {
            let limit = 262_144 + usize::from(visit == Visit::TooLarge);
            bytes.push_str(&" ".repeat(limit - bytes.len()));
        }
        assert_eq!(
            db.execute(
                "UPDATE vacancies SET record=?1 WHERE vacancy_id=?2",
                [bytes, vacancy.into()]
            )
            .unwrap(),
            1
        );
        db.close().unwrap();
    }

    fn exercise(visit: Visit, page: bool, prior: Option<(Earlier<'_>, bool)>) {
        let (owner, index, profile) = match visit {
            Visit::Sibling => ("first", 1, "namesake"),
            Visit::OtherWorkspace => ("second", 0, "unavailable"),
            _ => ("first", 0, "matched"),
        };
        let scratch = tempfile::tempdir_in(root().join("scratch")).unwrap();
        let subject = scratch.path().join("profile");
        fs::create_dir(&subject).unwrap();
        fs::set_permissions(&subject, fs::Permissions::from_mode(0o700)).unwrap();
        fs::create_dir(subject.join("writing")).unwrap();
        let original = root().join("profiles").join(profile);
        for name in [
            FILE,
            HISTORY,
            "campaigns.sqlite3",
            VACANCIES,
            "goals.sqlite3",
        ] {
            if original.join(name).exists() {
                fs::copy(original.join(name), subject.join(name)).unwrap();
            }
        }
        let saved = input("saved-official-occurrences.json");
        let expected = &saved[owner]["occurrences"][index];
        let candidate = &expected["candidate"];
        // The resolver receives only the ordinary row keys and controlled owner.
        // No supplied vacancy, index, packet or selection enters the child.
        let owner = json!({
            "owner":saved[owner]["owner"], "goal":saved[owner]["goal"],
            "occurrences":[{"candidate":{
                "assessmentId":candidate["assessmentId"],
                "campaignId":candidate["campaignId"]
            }}]
        });
        if visit == Visit::Expired {
            let db = Connection::open_with_flags(
                subject.join("campaigns.sqlite3"),
                OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
            )
            .unwrap();
            assert_eq!(
                db.execute(
                    "UPDATE campaigns SET plan=json_set(plan,'$.expiresAt',1) WHERE id=?1",
                    [candidate["campaignId"].as_str().unwrap()]
                )
                .unwrap(),
                1
            );
            db.close().unwrap();
        }
        change(
            &subject,
            visit,
            expected["selection"]["vacancyId"].as_str().unwrap(),
            prior.map(|(detail, _)| detail),
        );
        let path = subject.join(VACANCIES);
        let before = fs::read(&path).ok();
        let witness = File::options()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(&path)
            .ok();
        if !page {
            let mut observed = None;
            let result = with_fixture_history_child(&subject, &owner, 0, |held, posting, _, _| {
                with_saved_choice(held, posting, |choice, live| {
                    live()?;
                    exclusive(&path, "blocked");
                    assert!(
                        observed
                            .replace((choice.selection.clone(), choice.source.clone()))
                            .is_none()
                    );
                    live()
                })
            })
            .and_then(|v| v);
            check_choice(visit, expected, result, observed);
            assert_eq!(fs::read(&path).ok(), before);
            return;
        }
        let read = |visit: Visit| {
            let staged = AtomicBool::new(false);
            let run = || {
                with_fixture_history_child(&subject, &owner, 0, |held, posting, child, active| {
                    let reports = EmptyReports {
                        profile: File::open(&subject).unwrap(),
                        directory: File::open(subject.join("writing")).unwrap(),
                        applicant: held.applicant,
                    };
                    let attempts = Attempts {
                        visit,
                        active,
                        staged: AtomicBool::new(false),
                    };
                    let result = read_application_history_page(
                        held,
                        posting,
                        &child.pages,
                        None,
                        &reports,
                        &attempts,
                    );
                    staged.store(attempts.staged.load(SeqCst), SeqCst);
                    result
                })
                .and_then(|result| result)
            };
            let result = match visit {
                Visit::Locked => with_exclusive(&subject.join(VACANCIES), run),
                Visit::Sibling => with_exclusive(&subject.join(FILE), run),
                _ => run(),
            };
            assert_eq!(fs::read(&path).ok(), before);
            if let Some(file) = &witness {
                let held = file.metadata().unwrap();
                let now = fs::metadata(&path).unwrap();
                assert_eq!((held.dev(), held.ino()), (now.dev(), now.ino()));
            }
            let ready = matches!(
                visit,
                Visit::Original
                    | Visit::Sibling
                    | Visit::DuringPage
                    | Visit::AtLimit
                    | Visit::Expired
            ) && prior.is_none_or(|(_, valid)| valid);
            println!(
                "{visit:?} staged {} released {}",
                staged.load(SeqCst),
                result.is_ok()
            );
            assert_eq!(result.is_ok(), ready, "{visit:?} {prior:?}");
            assert_eq!(
                staged.load(SeqCst),
                ready || matches!(visit, Visit::ReversedMove | Visit::LostOwner)
            );
            if let Ok(page) = result {
                let body: Value = serde_json::from_str(&page).unwrap();
                assert_eq!(body["reports"], json!([]));
                assert_eq!(body["posting"]["sourceUrl"], expected["sourceUrl"]);
                if visit == Visit::Sibling {
                    assert_eq!(body["attempts"], json!([]));
                } else {
                    let prior = input("terminal.json");
                    assert_eq!(
                        body["attempts"],
                        json!([{"reference":prior["attemptId"],"preview":prior["review"]["vacancyTitle"],"outcome":"uncertain","receipt":null}])
                    );
                }
            }
            if visit == Visit::Missing {
                assert!(!subject.join(VACANCIES).exists());
            } else {
                exclusive(&subject.join(VACANCIES), "released");
            }
        };
        read(visit);
        if matches!(visit, Visit::ReversedMove | Visit::Locked) {
            read(Visit::Original);
        }
    }

    fn check(visit: Visit) {
        exercise(visit, true, None)
    }

    fn check_choice(
        visit: Visit,
        expected: &Value,
        result: Result<(), Unavailable>,
        observed: Option<(Selection, crate::vacancy_assessment::EvidenceSource)>,
    ) {
        use sha2::{Digest, Sha256};
        let eligible = matches!(
            visit,
            Visit::Original
                | Visit::Sibling
                | Visit::OtherWorkspace
                | Visit::Changed
                | Visit::AtLimit
        );
        println!("native choice {visit:?} confirmed {}", result.is_ok());
        assert_eq!(result.is_ok(), eligible, "{visit:?}");
        assert_eq!(observed.is_some(), eligible);
        if let Some((selection, source)) = observed {
            assert_eq!(selection.posting_index, Some(0));
            assert_eq!(json!(source.official_source), expected["source"]);
            if matches!(visit, Visit::Original | Visit::Changed) {
                let packet: Receipt =
                    serde_json::from_value(input("original-saved-packet.json")).unwrap();
                let mut original = packet.source().clone();
                if visit == Visit::Changed {
                    original.reference_state = "changed".into();
                }
                assert_eq!(original, source);
            }
            let revision = format!("{:x}", Sha256::digest(serde_json::to_vec(&source).unwrap()));
            let mut wanted = expected["selection"].clone();
            if visit == Visit::Changed {
                assert_ne!(wanted["revision"], revision);
                wanted["revision"] = json!(revision);
            }
            assert_eq!(selection.revision, revision);
            assert_eq!(json!(selection), wanted);
        }
    }

    #[test]
    fn the_native_choice_matches_independent_observed_and_changed_evidence() {
        if ran_apart() {
            return;
        }
        for visit in [
            Visit::Original,
            Visit::Sibling,
            Visit::OtherWorkspace,
            Visit::Changed,
            Visit::AtLimit,
            Visit::DifferentGoal,
            Visit::DifferentVacancy,
            Visit::DifferentTime,
            Visit::DifferentTitle,
            Visit::NoLead,
            Visit::SecondLead,
            Visit::DifferentVerification,
            Visit::DifferentSource,
            Visit::MissingPrevious,
            Visit::WrongPrevious,
            Visit::LaterPrevious,
            Visit::NoRow,
            Visit::Missing,
            Visit::TooLarge,
            Visit::WrongSchema,
        ] {
            exercise(visit, false, None)
        }
    }

    #[test]
    fn held_selection_and_namesakes_keep_their_own_history() {
        if ran_apart() {
            return;
        }
        for visit in [
            Visit::Original,
            Visit::Sibling,
            Visit::OtherWorkspace,
            Visit::Expired,
            Visit::EarlyWithdrawal,
            Visit::LostOwner,
        ] {
            check(visit)
        }
    }

    #[test]
    fn the_saved_vacancy_remains_held_during_the_actual_page() {
        if ran_apart() {
            return;
        }
        check(Visit::DuringPage);
    }

    #[test]
    fn a_busy_vacancy_cannot_release_an_earlier_choice() {
        if ran_apart() {
            return;
        }
        check(Visit::Locked);
    }

    #[test]
    fn a_missing_vacancy_cannot_release_an_earlier_choice() {
        if ran_apart() {
            return;
        }
        check(Visit::Missing);
    }

    #[test]
    fn a_changed_reference_cannot_match_the_original_observed_packet() {
        if ran_apart() {
            return;
        }
        check(Visit::Changed);
    }

    #[test]
    fn a_crossed_source_cannot_match_an_earlier_choice() {
        if ran_apart() {
            return;
        }
        check(Visit::DifferentSource);
    }

    #[test]
    fn changing_and_restoring_the_vacancy_after_serialization_invalidates_that_read() {
        if ran_apart() {
            return;
        }
        check(Visit::ReversedMove);
    }

    #[test]
    fn invalid_current_or_previous_observations_cannot_supply_a_selection() {
        if ran_apart() {
            return;
        }
        for visit in [
            Visit::DifferentGoal,
            Visit::DifferentVacancy,
            Visit::DifferentVerification,
            Visit::DifferentTime,
            Visit::DifferentTitle,
            Visit::NoLead,
            Visit::SecondLead,
            Visit::MissingPrevious,
            Visit::WrongPrevious,
            Visit::LaterPrevious,
            Visit::NoRow,
            Visit::WrongSchema,
        ] {
            check(visit);
        }
    }

    #[test]
    fn the_saved_record_bound_applies_before_decoding() {
        if ran_apart() {
            return;
        }
        check(Visit::AtLimit);
        check(Visit::TooLarge);
    }

    // The sibling has a proved-empty Campaign mail history. A valid changed
    // reference must still release that page without borrowing the busy packet.
    mod earlier {
        use super::{Earlier::*, *};

        fn sibling(detail: Earlier<'_>, valid: bool) {
            exercise(Visit::Sibling, true, Some((detail, valid)));
        }

        #[test]
        fn keep_untrimmed_details_and_absent_optional_fields() {
            if ran_apart() {
                return;
            }
            sibling(Detail("employer", None), true);
            sibling(Detail("locationText", None), true);
            sibling(Detail("title", Some("  Earlier position  ")), true);
            sibling(Detail("title", Some("Earlier\nposition")), true);
            sibling(Detail("employer", Some("A\r\nBakery")), true);
            sibling(Detail("locationText", Some("\tDistrict\r\n")), true);
        }

        #[test]
        fn present_details_must_be_nonblank_and_well_formed() {
            if ran_apart() {
                return;
            }
            sibling(Detail("title", None), false);
            for name in ["title", "employer", "locationText"] {
                for bad in ["", " \t\r\n", "\u{a0}", "A\u{b}B", "A\u{90}B"] {
                    sibling(Detail(name, Some(bad)), false);
                }
            }
        }

        #[test]
        fn enforce_the_original_utf8_byte_limit_including_spaces() {
            if ran_apart() {
                return;
            }
            for name in ["title", "employer", "locationText"] {
                for mut value in ["a".repeat(1024), "é".repeat(512), "🪷".repeat(256)] {
                    sibling(Detail(name, Some(&value)), true);
                    value.push(' ');
                    sibling(Detail(name, Some(&value)), false);
                }
            }
        }

        #[test]
        fn accept_only_a_whole_second_that_fits_the_saved_clock() {
            if ran_apart() {
                return;
            }
            sibling(Time("1677-09-21T00:12:44Z"), true);
            sibling(Time("1677-09-21T00:12:43Z"), false);
            sibling(Time("1600-01-01T00:00:00Z"), false);
            sibling(Time("2024-01-01T00:00:00.000000001Z"), false);
            sibling(Time("2024-01-01T00:00:00+00:00"), false);
            sibling(Time("2024-02-31T12:00:00Z"), false);
        }

        #[test]
        fn require_the_same_instant_and_an_earlier_observation() {
            if ran_apart() {
                return;
            }
            sibling(RelativeSeconds(-1), true);
            sibling(RelativeSeconds(0), false);
            sibling(RelativeSeconds(1), false);
            for name in ["observedOpenAt", "verifiedOpenAt", "lastSeenAt"] {
                sibling(SourceTime(name), false);
            }
        }

        #[test]
        fn accept_an_alias_of_the_same_posting_only() {
            if ran_apart() {
                return;
            }
            sibling(
                Url("https://job-boards.greenhouse.io/synthetic/jobs/43"),
                true,
            );
            sibling(Url("https://boards.greenhouse.io/synthetic/jobs/42"), false);
        }
    }
}
