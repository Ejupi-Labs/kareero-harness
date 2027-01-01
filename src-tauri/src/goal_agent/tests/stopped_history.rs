//! Each case kills a real process inside a save of the application history.
//! Then it does what start-up does and uses the history again. The transport
//! writes one line per call to a file, so that calls count across processes.

use super::*;
use crate::{
    recover_stopped_application_history,
    stopped_save::tests::{Cut, pause},
};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const HISTORY: &str = "goal-agent.sqlite3";
const JOURNAL: &str = "goal-agent.sqlite3-journal";
const STEP: &str = "KAREERO_STOPPED_HISTORY_STEP";
const WORK: &str = "KAREERO_STOPPED_HISTORY_WORK";
const ROOT: &str = "KAREERO_STOPPED_HISTORY_ROOT";
const CUT: &str = "KAREERO_STOPPED_HISTORY_CUT";
const CHILD: &str = "goal_agent::tests::stopped_history::stopped_history_child";
const BROWSER_CHILD: &str = "campaign::verify::application_channel::tests::reviewed_companion_delivery_verifies_placement_and_settles_only_a_matching_receipt";

/// Files the two processes share: the pause signal, the calls and the input.
fn work(name: &str) -> Option<PathBuf> {
    std::env::var_os(WORK).map(|work| PathBuf::from(work).join(name))
}

fn record_call() {
    if let Some(log) = work("calls") {
        let mut log = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(log)
            .unwrap();
        log.write_all(b"call\n").unwrap();
    }
}

fn calls(work: &Path) -> usize {
    fs::read_to_string(work.join("calls")).map_or(0, |log| log.lines().count())
}

fn cut() -> Cut {
    let name = std::env::var(CUT).unwrap();
    Cut::BOTH
        .into_iter()
        .find(|cut| cut.name() == name)
        .unwrap()
}

/// The browser journey calls this before the person's approval to submit.
pub(crate) fn before_submission(root: &Path, goal: uuid::Uuid, attempt: uuid::Uuid) {
    let Ok(step) = std::env::var(STEP) else {
        return;
    };
    fs::write(
        work("attempt").unwrap(),
        format!("{}\n{goal}\n{attempt}", root.display()),
    )
    .unwrap();
    // Submitting saves the approval first and the claim second. Each save is followed
    // by the one which keeps it through a power cut.
    if step == "browser-claim" {
        pause::arm_after(2, HISTORY, Cut::Pages, &work("paused").unwrap());
    }
}

/// The browser journey calls this where it would activate the employer's form.
pub(crate) fn provider_reached() {
    let Ok(step) = std::env::var(STEP) else {
        return;
    };
    record_call();
    if step == "browser-settle" {
        pause::arm(HISTORY, cut(), &work("paused").unwrap());
    }
}

/// A transport which records each call in the shared file.
struct LoggedMail {
    mail: FakeMail,
    hold_the_sent_mark: bool,
    lose_power: bool,
}
impl Mail for LoggedMail {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        self.mail.account(id, generation)
    }
    async fn send(&self, message: Envelope) -> MailResult {
        record_call();
        if self.lose_power {
            pause::cut_power(&work("paused").unwrap());
        }
        if self.hold_the_sent_mark {
            pause::arm(HISTORY, cut(), &work("paused").unwrap());
        }
        self.mail.send(message).await
    }
    async fn reconcile(&self, lookup: Lookup) -> MailResult {
        self.mail.reconcile(lookup).await
    }
}

fn save_note(root: &Path, note: &str) -> Result<Session> {
    let revision = Store::new(root).read(FIRST)?.revision;
    update(
        root,
        &FakeMail::default(),
        UpdateInput {
            goal_id: FIRST.into(),
            request_id: new_id(),
            expected_revision: revision,
            action: UpdateAction::SaveContext { note: note.into() },
        },
    )
}

fn send(root: &Path, mail: &impl Mail, input: &serde_json::Value) -> Result<Session> {
    tauri::async_runtime::block_on(delivery::send(
        root,
        &LiveOperations::default(),
        mail,
        serde_json::from_value(input.clone()).unwrap(),
    ))
}

/// The save that the parent kills, made through the same functions as the app.
#[test]
fn stopped_history_child() {
    let Ok(step) = std::env::var(STEP) else {
        return;
    };
    let root = PathBuf::from(std::env::var_os(ROOT).unwrap());
    let mail = LoggedMail {
        mail: FakeMail::default(),
        hold_the_sent_mark: step == "settle",
        lose_power: step == "power",
    };
    if step == "power" {
        pause::watch_removals(&root, HISTORY);
    }
    if step == "portal-power" {
        pause::watch_removals(&root, HISTORY);
        let source = serde_json::from_slice(&fs::read(work("source").unwrap()).unwrap()).unwrap();
        history::claim_portal(&root, &source, &new_id()).unwrap();
        // The browser would submit the form here.
        record_call();
        pause::cut_power(&work("paused").unwrap());
    }
    if step == "slow" {
        save_slowly(&root);
        return;
    }
    if step == "told" {
        save_when_told(&root);
        return;
    }
    if step == "rhythm" || step == "nonstop" {
        keep_saving(&root, step == "rhythm");
        return;
    }
    if step == "exclude" {
        pause::arm(HISTORY, cut(), &work("paused").unwrap());
        exclude(&root).unwrap();
    } else if step == "save" {
        pause::arm(HISTORY, cut(), &work("paused").unwrap());
        save_note(&root, "An unfinished note.").unwrap();
    } else {
        let input = serde_json::from_slice(&fs::read(work("send").unwrap()).unwrap()).unwrap();
        if step == "claim" {
            pause::arm(HISTORY, cut(), &work("paused").unwrap());
        }
        send(&root, &mail, &input).unwrap();
    }
    panic!("the save was not held");
}

struct Held(Child);
impl Held {
    fn kill(mut self) {
        self.0.kill().unwrap();
        self.0.wait().unwrap();
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(test: &str, step: &str, work: &Path, root: &Path, cut: Cut) -> Held {
    let _ = fs::remove_file(work.join("paused"));
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env(STEP, step)
        .env(WORK, work)
        .env(ROOT, root)
        .env(CUT, cut.name())
        // A killed journey leaves its profile here, to be removed with `work`.
        .env("TMPDIR", work)
        .env("TMP", work)
        .env("TEMP", work)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut held = Held(child);
    let deadline = Instant::now() + Duration::from_secs(120);
    while !work.join("paused").exists() {
        assert!(
            held.0.try_wait().unwrap().is_none(),
            "the {step} child ended before its save"
        );
        assert!(Instant::now() < deadline, "the {step} child never paused");
        std::thread::sleep(Duration::from_millis(5));
    }
    held
}

/// The killed save left its journal, and start-up ends it.
fn restart(root: &Path) {
    assert!(root.join(JOURNAL).exists());
    assert_eq!(
        Store::new(root).read(FIRST).unwrap_err().code,
        "store_unavailable"
    );
    recover_stopped_application_history(root);
    assert!(!root.join(JOURNAL).exists());
}

/// The claims in the history, which has no submission table before the first claim.
fn claims(root: &Path) -> (i64, i64) {
    let db = rusqlite::Connection::open(root.join(HISTORY)).unwrap();
    let count = |table: &str| {
        let exists: bool = db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name=?1)",
                [table],
                |row| row.get(0),
            )
            .unwrap();
        if !exists {
            return 0;
        }
        db.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .unwrap()
    };
    (count("delivery_claims"), count("submission_sources"))
}

#[test]
fn an_interrupted_agent_save_is_ended_at_start_and_the_session_reads_again() {
    for cut in Cut::BOTH {
        let work = tempfile::tempdir().unwrap();
        let f = Fixture::new();
        save_note(f.root(), "Keep this note.").unwrap();
        start(CHILD, "save", work.path(), f.root(), cut).kill();
        restart(f.root());
        assert_eq!(f.session(FIRST).context.note, "Keep this note.");
        save_note(f.root(), "Saved after the restart.").unwrap();
    }
}

#[test]
fn an_interrupted_first_save_leaves_a_history_which_reads_and_saves() {
    for cut in Cut::BOTH {
        let work = tempfile::tempdir().unwrap();
        let f = Fixture::new();
        start(CHILD, "save", work.path(), f.root(), cut).kill();
        recover_stopped_application_history(f.root());
        assert!(!f.root().join(JOURNAL).exists());
        assert_eq!(f.session(FIRST).revision, 0);
        assert_eq!(save_note(f.root(), "Saved.").unwrap().revision, 1);
    }
}

fn exclude(root: &Path) -> Result<serde_json::Value> {
    crate::goal_agent::employer_exclusions::execute(
        root,
        crate::goal_agent::employer_exclusions::Input::Add {
            goal_id: FIRST.into(),
            name: "Excluded employer".into(),
            domain: None,
            all_goals: true,
            vacancy_id: None,
            include_board: false,
        },
    )
}

#[test]
fn a_history_stopped_while_it_gains_exclusions_keeps_every_record() {
    for cut in Cut::BOTH {
        let work = tempfile::tempdir().unwrap();
        let f = Fixture::new();
        let (first, _) = two_approvals(&f);
        send(f.root(), &FakeMail::default(), &first).unwrap();
        let before = claims(f.root());
        start(CHILD, "exclude", work.path(), f.root(), cut).kill();
        restart(f.root());
        assert_eq!(claims(f.root()), before);
        assert_eq!(
            f.session(FIRST).applications[0].status,
            DeliveryStatus::Sent
        );
        exclude(f.root()).unwrap();
        assert_eq!(claims(f.root()), before);
    }
}

/// An approved application, and the same posting approved under another goal.
fn two_approvals(f: &Fixture) -> (serde_json::Value, serde_json::Value) {
    f.fact(
        None,
        "Mapped coastal plants and documented the observations.",
    );
    let [first, second] = [FIRST, SECOND].map(|goal| {
        let application = f.review(goal, "example/coast");
        serde_json::to_value(f.approve(goal, application)).unwrap()
    });
    (first, second)
}

#[test]
fn a_claim_stopped_before_its_commit_leaves_no_claim_and_nothing_sent() {
    for cut in Cut::BOTH {
        let work = tempfile::tempdir().unwrap();
        let f = Fixture::new();
        let (first, _) = two_approvals(&f);
        fs::write(work.path().join("send"), first.to_string()).unwrap();
        start(CHILD, "claim", work.path(), f.root(), cut).kill();
        restart(f.root());
        assert_eq!(calls(work.path()), 0);
        assert_eq!(claims(f.root()), (0, 0));
        let application = &f.session(FIRST).applications[0];
        assert_eq!(application.status, DeliveryStatus::Approved);
        assert_eq!(application.attempt_id, None);
        // The person can send it, once.
        let mail = FakeMail::default();
        send(f.root(), &mail, &first).unwrap();
        assert_eq!(mail.sends.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn a_committed_claim_survives_a_stopped_sent_mark_and_nothing_is_sent_again() {
    for cut in Cut::BOTH {
        let work = tempfile::tempdir().unwrap();
        let f = Fixture::new();
        let (first, second) = two_approvals(&f);
        fs::write(work.path().join("send"), first.to_string()).unwrap();
        start(CHILD, "settle", work.path(), f.root(), cut).kill();
        restart(f.root());
        assert_eq!(calls(work.path()), 1);
        assert_eq!(claims(f.root()), (1, 1));
        assert_eq!(
            f.session(FIRST).applications[0].status,
            DeliveryStatus::Uncertain
        );
        let mail = FakeMail::default();
        send(f.root(), &mail, &first).unwrap();
        assert_eq!(
            send(f.root(), &mail, &second).unwrap_err().code,
            "duplicate_application"
        );
        assert_eq!(mail.sends.load(Ordering::SeqCst), 0);
        assert_eq!(calls(work.path()), 1);
    }
}

#[test]
fn a_power_cut_after_the_message_left_keeps_the_claim() {
    let work = tempfile::tempdir().unwrap();
    let f = Fixture::new();
    let (first, second) = two_approvals(&f);
    fs::write(work.path().join("send"), first.to_string()).unwrap();
    start(CHILD, "power", work.path(), f.root(), Cut::Pages).kill();
    recover_stopped_application_history(f.root());
    assert_eq!(claims(f.root()), (1, 1));
    assert_eq!(
        f.session(FIRST).applications[0].status,
        DeliveryStatus::Uncertain
    );
    let mail = FakeMail::default();
    send(f.root(), &mail, &first).unwrap();
    assert_eq!(
        send(f.root(), &mail, &second).unwrap_err().code,
        "duplicate_application"
    );
    assert_eq!(mail.sends.load(Ordering::SeqCst), 0);
    assert_eq!(calls(work.path()), 1);
}

/// The browser form and the test portal claim through this save.
#[test]
fn a_power_cut_after_a_form_was_submitted_keeps_the_claim() {
    let work = tempfile::tempdir().unwrap();
    let f = Fixture::new();
    save_note(f.root(), "Keep this note.").unwrap();
    let source = crate::vacancy_assessment::EvidenceSource {
        goal_id: FIRST.into(),
        goal_title: "Fixture goal".into(),
        vacancy_id: "fixture-vacancy".into(),
        listing_id: "fixture-post".into(),
        listing_title: "Fixture role".into(),
        provider: "fixture-source".into(),
        posting_index: None,
        source: None,
        observed_at: "2026-01-01T00:00:00Z".into(),
        last_checked_at: None,
        reference_state: "observed".into(),
        advertised_type: None,
        browser_observation: None,
        official_source: None,
        manual_observation: None,
    };
    fs::write(
        work.path().join("source"),
        serde_json::to_vec(&source).unwrap(),
    )
    .unwrap();
    start(CHILD, "portal-power", work.path(), f.root(), Cut::Pages).kill();
    recover_stopped_application_history(f.root());
    assert_eq!(calls(work.path()), 1);
    assert_eq!(
        history::claim_portal(f.root(), &source, &new_id())
            .unwrap_err()
            .code,
        "duplicate_application"
    );
}

struct Submission {
    root: PathBuf,
    goal: String,
    attempt: uuid::Uuid,
}
impl Submission {
    fn read(work: &Path) -> Self {
        let saved = fs::read_to_string(work.join("attempt")).unwrap();
        let mut lines = saved.lines();
        Self {
            root: lines.next().unwrap().into(),
            goal: lines.next().unwrap().into(),
            attempt: lines.next().unwrap().parse().unwrap(),
        }
    }

    fn state(&self) -> (String, i64) {
        let status = companion_application::status(&self.root, &self.goal, self.attempt).unwrap();
        let state = serde_json::to_value(status.receipt.unwrap().state).unwrap();
        let claimed = Store::new(&self.root)
            .read_history(|db| {
                Ok(db.query_row(
                    "SELECT count(*) FROM submission_sources WHERE attempt=?1",
                    [self.attempt.to_string()],
                    |row| row.get(0),
                )?)
            })
            .unwrap()
            .unwrap();
        (state.as_str().unwrap().into(), claimed)
    }

    fn stop_unsubmitted(&self) {
        let status = companion_application::status(&self.root, &self.goal, self.attempt).unwrap();
        let request = companion_application::RequestBinding {
            request_id: uuid::Uuid::new_v4(),
            attempt_id: self.attempt,
            expected_revision: status.revision,
            review_digest: status.receipt.unwrap().review_digest,
        };
        let answer = crate::goal_agent::delivery_reports::Answer::NotSubmitted;
        companion_application::stop(&self.root, &self.goal, &request, answer).unwrap();
    }

    /// Another attempt at the same posting.
    fn claim_again(&self) -> Result<()> {
        let status = companion_application::status(&self.root, &self.goal, self.attempt).unwrap();
        let (packet, _) = status.receipt.unwrap().binding.materials(&self.root)?;
        history::claim_portal(&self.root, packet.source(), &new_id())
    }
}

#[test]
fn a_browser_claim_stopped_before_its_commit_keeps_the_filled_form_reserved() {
    let work = tempfile::tempdir().unwrap();
    start(
        BROWSER_CHILD,
        "browser-claim",
        work.path(),
        work.path(),
        Cut::Pages,
    )
    .kill();
    let submission = Submission::read(work.path());
    restart(&submission.root);
    assert_eq!(calls(work.path()), 0);
    // Reserved when it was filled: only the person's answer frees the job.
    assert_eq!(submission.state(), ("approved".into(), 1));
    assert_eq!(
        submission.claim_again().unwrap_err().code,
        "duplicate_application"
    );
    submission.stop_unsubmitted();
    assert_eq!(submission.state(), ("stopped".into(), 0));
    submission.claim_again().unwrap();
}

#[test]
fn a_committed_browser_claim_survives_a_stopped_confirmation() {
    for cut in Cut::BOTH {
        let work = tempfile::tempdir().unwrap();
        start(
            BROWSER_CHILD,
            "browser-settle",
            work.path(),
            work.path(),
            cut,
        )
        .kill();
        let submission = Submission::read(work.path());
        restart(&submission.root);
        assert_eq!(calls(work.path()), 1);
        assert_eq!(submission.state(), ("uncertain".into(), 1));
        assert_eq!(
            submission.claim_again().unwrap_err().code,
            "duplicate_application"
        );
    }
}

fn files(root: &Path) -> (Vec<u8>, Vec<u8>) {
    (
        fs::read(root.join(HISTORY)).unwrap(),
        fs::read(root.join(JOURNAL)).unwrap(),
    )
}

#[test]
fn a_start_while_another_process_saves_changes_nothing() {
    let work = tempfile::tempdir().unwrap();
    let f = Fixture::new();
    save_note(f.root(), "Keep this note.").unwrap();
    let held = start(CHILD, "save", work.path(), f.root(), Cut::Pages);
    let before = files(f.root());
    recover_stopped_application_history(f.root());
    assert_eq!(files(f.root()), before);
    held.kill();
    recover_stopped_application_history(f.root());
    assert_eq!(f.session(FIRST).context.note, "Keep this note.");
}

#[test]
fn a_foreign_journal_stays_refused_and_unchanged() {
    let f = Fixture::new();
    save_note(f.root(), "Keep this note.").unwrap();
    fs::write(f.root().join(JOURNAL), b"unproved original").unwrap();
    // Private like the history itself, so that only its content is in question.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(f.root().join(JOURNAL), fs::Permissions::from_mode(0o600)).unwrap();
    }
    let before = files(f.root());
    recover_stopped_application_history(f.root());
    assert_eq!(files(f.root()), before);
    assert_eq!(
        Store::new(f.root()).read(FIRST).unwrap_err().code,
        "store_unavailable"
    );
}

/// Someone restores an older copy of the history beside the newer leftover.
#[test]
fn a_journal_of_a_later_history_stays_refused_and_unchanged() {
    let work = tempfile::tempdir().unwrap();
    let f = Fixture::new();
    save_note(f.root(), "An older note.").unwrap();
    let older = fs::read(f.root().join(HISTORY)).unwrap();
    save_note(f.root(), "A newer note.").unwrap();
    start(CHILD, "save", work.path(), f.root(), Cut::Pages).kill();
    fs::write(f.root().join(HISTORY), older).unwrap();
    let before = files(f.root());
    recover_stopped_application_history(f.root());
    assert_eq!(files(f.root()), before);
    assert_eq!(
        Store::new(f.root()).read(FIRST).unwrap_err().code,
        "store_unavailable"
    );
}

#[test]
fn a_recovery_control_keeps_a_stopped_save_as_it_is() {
    let work = tempfile::tempdir().unwrap();
    let f = Fixture::new();
    save_note(f.root(), "Keep this note.").unwrap();
    start(CHILD, "save", work.path(), f.root(), Cut::Pages).kill();
    fs::create_dir(f.root().join("application-history-recovery")).unwrap();
    let before = files(f.root());
    recover_stopped_application_history(f.root());
    assert_eq!(files(f.root()), before);
}

#[test]
fn a_start_without_a_profile_creates_nothing() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("absent");
    recover_stopped_application_history(&root);
    assert!(!root.exists());
}

/// How long the slow save lasts: two turns of the repair and more.
const SLOW_SAVE: Duration = Duration::from_secs(9);
const SLOW_NOTE: &str = "A slow save ended by itself.";

/// One ordinary save which is alive and takes long.
fn save_slowly(root: &Path) {
    Store::new(root)
        .checkpoint(FIRST, |tx, session| {
            // The journal exists from the first change on. SQLite writes nothing for a
            // value which stays the same, so the state gets a space at its end.
            tx.execute(
                "UPDATE sessions SET state=state||' ' WHERE goal_id=?1",
                [FIRST],
            )?;
            assert!(root.join(JOURNAL).exists());
            fs::write(work("paused").unwrap(), b"saving").unwrap();
            std::thread::sleep(SLOW_SAVE);
            // Nobody ended this save while it was being made.
            assert!(root.join(JOURNAL).exists());
            session.event("note", SLOW_NOTE)
        })
        .unwrap();
}

/// Save another goal again and again, until the parent says to stop.
fn keep_saving(root: &Path, with_pauses: bool) {
    let mut saved = false;
    while !work("stop").unwrap().exists() {
        let note = UpdateAction::SaveContext {
            note: "Another goal.".into(),
        };
        let done = Store::new(root).read(SECOND).and_then(|session| {
            update(
                root,
                &FakeMail::default(),
                UpdateInput {
                    goal_id: SECOND.into(),
                    request_id: new_id(),
                    expected_revision: session.revision,
                    action: note,
                },
            )
        });
        // The other process may be saving, and then this save is refused.
        if done.is_ok() && !saved {
            saved = true;
            fs::write(work("paused").unwrap(), b"saving").unwrap();
        }
        if with_pauses {
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

/// A save of another goal which another process makes while the history is read: it meets the
/// first reading and ends once that reading has been refused.
fn save_when_told(root: &Path) {
    Store::new(root)
        .checkpoint(SECOND, |tx, session| {
            tx.execute(
                "UPDATE sessions SET state=state||' ' WHERE goal_id=?1",
                [SECOND],
            )?;
            fs::write(work("paused").unwrap(), b"saving").unwrap();
            let until = Instant::now() + Duration::from_secs(120);
            while !work("release").unwrap().exists() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(2));
            }
            session.event("note", SLOW_NOTE)
        })
        .unwrap();
}

#[test]
fn a_reading_which_a_save_interrupts_is_made_again_and_the_send_goes_through() {
    let work = tempfile::tempdir().unwrap();
    let f = Fixture::new();
    let (first, _) = two_approvals(&f);
    let saver = std::rc::Rc::new(std::cell::RefCell::new(None));
    let refused = std::rc::Rc::new(std::cell::Cell::new(false));
    let (held, root, files) = (saver.clone(), f.root().to_owned(), work.path().to_owned());
    store::WHERE_A_SAVE_MEETS_A_READING.set(Some(Box::new(move || {
        if held.borrow().is_none() {
            let child = start(CHILD, "told", &files, &root, Cut::Pages);
            *held.borrow_mut() = Some(child);
        }
    })));
    let (seen, release) = (refused.clone(), work.path().join("release"));
    store::AFTER_A_REFUSED_READING.set(Some(Box::new(move || {
        seen.set(true);
        fs::write(&release, b"release").unwrap();
    })));
    let mail = FakeMail::default();
    let outcome = send(f.root(), &mail, &first);
    store::WHERE_A_SAVE_MEETS_A_READING.set(None);
    store::AFTER_A_REFUSED_READING.set(None);
    assert!(refused.get());
    assert_eq!(
        outcome.unwrap().applications[0].status,
        DeliveryStatus::Sent
    );
    assert_eq!(mail.sends.load(Ordering::SeqCst), 1);
    let mut child = saver.borrow_mut().take().unwrap();
    assert!(child.0.wait().unwrap().success());
}

#[test]
fn no_save_of_an_answer_begins_after_its_limit() {
    let f = Fixture::new();
    save_note(f.root(), "Keep this note.").unwrap();
    // A save of this history stays in progress, so each recovery waits for it.
    let saving = rusqlite::Connection::open(f.root().join(HISTORY)).unwrap();
    saving
        .execute_batch("BEGIN IMMEDIATE; UPDATE sessions SET state=state||' ';")
        .unwrap();
    // The third failure comes just before the limit and its recovery ends after it.
    let claimed = Instant::now() - Duration::from_secs(59);
    let mut began = Vec::new();
    let outcome: Result<()> =
        tauri::async_runtime::block_on(delivery::save_until_limit(f.root(), claimed, || {
            began.push(claimed.elapsed());
            Err(AgentError::new("store_unavailable"))
        }));
    assert_eq!(outcome.unwrap_err().code, "store_unavailable");
    assert!(began.iter().all(|at| *at < Duration::from_secs(60)));
    drop(saving);
}

/// Another process stops in the middle of a save and leaves its journal.
pub(crate) fn leave_a_stopped_save(root: &Path, cut: Cut) {
    let work = tempfile::tempdir().unwrap();
    start(CHILD, "save", work.path(), root, cut).kill();
    assert!(root.join(JOURNAL).exists());
}

/// Gmail answers while another process is in the middle of a save.
struct AnswersBesideASave<'a> {
    mail: FakeMail,
    work: &'a Path,
    root: &'a Path,
    /// Where that process is killed. `None` leaves it alive and slow.
    dies_at: Option<Cut>,
    alive: std::sync::Mutex<Option<Held>>,
}
impl Mail for AnswersBesideASave<'_> {
    fn account(&self, id: &str, generation: &str) -> Result<Account> {
        self.mail.account(id, generation)
    }
    async fn send(&self, message: Envelope) -> MailResult {
        match self.dies_at {
            Some(cut) => leave_a_stopped_save(self.root, cut),
            None => {
                let held = start(CHILD, "slow", self.work, self.root, Cut::Pages);
                *self.alive.lock().unwrap() = Some(held);
            }
        }
        self.mail.send(message).await
    }
    async fn reconcile(&self, lookup: Lookup) -> MailResult {
        self.mail.reconcile(lookup).await
    }
}

#[test]
fn the_answer_is_saved_although_a_process_died_or_is_slow_in_its_save() {
    for dies_at in [Some(Cut::Journal), Some(Cut::Pages), None] {
        let work = tempfile::tempdir().unwrap();
        let f = Fixture::new();
        let (first, _) = two_approvals(&f);
        let mail = AnswersBesideASave {
            mail: FakeMail::default(),
            work: work.path(),
            root: f.root(),
            dies_at,
            alive: std::sync::Mutex::new(None),
        };
        let session = send(f.root(), &mail, &first).unwrap();
        assert_eq!(session.applications[0].status, DeliveryStatus::Sent);
        assert_eq!(mail.mail.sends.load(Ordering::SeqCst), 1);
        assert_eq!(claims(f.root()), (1, 1));
        assert!(!f.root().join(JOURNAL).exists());
        if let Some(mut held) = mail.alive.lock().unwrap().take() {
            // Its save was never ended for it: it finished and is still there.
            assert!(held.0.wait().unwrap().success());
            let events = f.session(FIRST).events;
            assert!(events.iter().any(|event| event.detail == SLOW_NOTE));
        }
    }
}

#[test]
fn a_reviewed_send_beside_a_saving_process_goes_through_or_claims_nothing() {
    for step in ["rhythm", "nonstop"] {
        for _ in 0..3 {
            let work = tempfile::tempdir().unwrap();
            let f = Fixture::new();
            let (first, _) = two_approvals(&f);
            let mut saver = start(CHILD, step, work.path(), f.root(), Cut::Pages);
            let mail = FakeMail::default();
            let outcome = send(f.root(), &mail, &first);
            fs::write(work.path().join("stop"), b"stop").unwrap();
            assert!(saver.0.wait().unwrap().success());
            let sends = mail.sends.load(Ordering::SeqCst);
            let status = f.session(FIRST).applications[0].status;
            if step == "rhythm" || sends > 0 {
                assert_eq!(outcome.unwrap().applications[0].status, status);
                assert_eq!(status, DeliveryStatus::Sent);
                assert_eq!(sends, 1);
                assert_eq!(claims(f.root()), (1, 1));
            } else {
                // Refused, or closed because its claim could not be confirmed.
                assert!(matches!(
                    status,
                    DeliveryStatus::Approved | DeliveryStatus::NotSent
                ));
                assert_eq!(claims(f.root()), (0, 0));
            }
        }
    }
}
