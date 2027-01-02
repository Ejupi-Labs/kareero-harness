//! A save of an application report which stopped, completed or finished from
//! the History entry. Each case uses its own isolated account.
use super::super::report_recovery::{ReportRecovery, recover_original};
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::anchor::{
        FirstApplicantAuthority,
        report_store::{self, stopped_first_save},
        route_checks::Between,
        with_protected_writing,
    },
    applicant_enrollment_commands::NamedEnrollmentResult,
    applicant_enrollment_review::{
        ApplicantSetupReviews, ReviewAction, ReviewStatus, local_letter_test_owner,
    },
    prior_application_history::ReportRequest,
    recorded_object::renumbered_disk,
};
use serde_json::json;
use std::{cell::Cell, cell::RefCell, rc::Rc};

const RECORD: &str = "prior-application-reports.owner";
const SPENT: &str = "prior-application-reports.spent";
const MAIN: &str = "prior-application-reports.sqlite3";
const JOURNAL: &str = "prior-application-reports.sqlite3-journal";
const SET_UP: &str = "set-up-again";
const FINISH: &str = "finish-save";

struct Account {
    profile: PathBuf,
    config: PathBuf,
    writing: PathBuf,
    goal: Uuid,
    row: ShortlistRow,
    unused: Vec<u8>,
}

/// One open History entry. A new one is what a restart opens.
struct Open {
    entries: Entries,
    caller: Caller,
    authority: FirstApplicantAuthority,
    child: Uuid,
}

impl Account {
    fn enroll() -> Self {
        let (profile, config) = local_letter_test_owner::isolated_location();
        let reviews = ApplicantSetupReviews::default();
        let ReviewStatus::Generation { generation } =
            reviews.review(ReviewAction::ReadGeneration, None)
        else {
            panic!("expected unreviewed enrollment");
        };
        let request = serde_json::from_value(json!({
            "predecessor": generation,
            "requestId": Uuid::new_v4(),
        }))
        .unwrap();
        let ReviewStatus::NamedProposal { presentation } = reviews.review_for_window(
            ReviewAction::ReviewNamedNewForWriting {
                request,
                display_name: "Synthetic applicant".into(),
            },
            Some(&profile),
            Some(&config),
        ) else {
            panic!("expected original applicant review");
        };
        let (confirmed, _) =
            reviews.confirm_named_with_writing(&config, &profile, presentation.review_id);
        assert!(matches!(
            confirmed,
            NamedEnrollmentResult::Confirmed {
                restart_verified: true,
                ..
            }
        ));
        let writing = report_store::writing_directory(&config, &profile);
        let (goal, [row, _], _) = crate::campaign::save_report_email_occurrences(&profile);
        let unused = fs::read(config.join("applicant-enrollment").join(RECORD)).unwrap();
        Self {
            profile,
            config,
            writing,
            goal,
            row,
            unused,
        }
    }

    fn control(&self, leaf: &str) -> PathBuf {
        self.config.join("applicant-enrollment").join(leaf)
    }

    fn files(&self) -> [PathBuf; 4] {
        [
            self.control(RECORD),
            self.control(SPENT),
            self.writing.join(MAIN),
            self.writing.join(JOURNAL),
        ]
    }

    /// Every file of the store, with its absence, for a comparison of every byte.
    fn bytes(&self) -> [Option<Vec<u8>>; 4] {
        self.files().map(|path| fs::read(path).ok())
    }

    fn open(&self) -> Open {
        let (entries, caller, authority, child) =
            open_report_entry(&self.profile, &self.config, self.goal, self.row, |_| {});
        Open {
            entries,
            caller,
            authority,
            child,
        }
    }

    /// The record keeps its object and its unused line; the rest is removed.
    fn forget(&self) {
        cut_to(&self.control(RECORD), self.unused.len());
        assert!(fs::read(self.control(RECORD)).unwrap() == self.unused);
        for path in &self.files()[1..] {
            match fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    panic!("the store could not be reset")
                }
                _ => {}
            }
        }
    }

    /// Open the page as after a restart, and require that nothing was written.
    fn page(&self) -> (Open, Value) {
        let open = self.open();
        let before = self.bytes();
        let view = open.read();
        assert!(before == self.bytes(), "opening the page wrote");
        (open, view)
    }

    /// The page offers set up, a save alone refuses and writes nothing, the
    /// action completes the store, and then one report and one read work.
    fn complete_and_use(&self) {
        let (open, view) = self.page();
        assert!(state(&view) == Some(SET_UP), "set up was not offered");
        let before = self.bytes();
        assert!(open.offer().is_err());
        assert!(
            with_protected_writing(
                &self.config,
                &self.profile,
                WritingAccess::Write,
                report_store::prepare_first,
            )
            .is_err()
        );
        assert!(before == self.bytes(), "a save alone wrote");
        let view = open.recover(RecoveryAction::SetUp);
        assert_empty(&view);
        let after = self.bytes();
        assert_empty(&open.recover(RecoveryAction::SetUp));
        assert_empty(&open.recover(RecoveryAction::Finish));
        assert!(after == self.bytes(), "a repeated action wrote");
        open.report_once();
        let (_, view) = self.page();
        assert!(view["reports"].as_array().unwrap().len() == 1);
    }

    /// The lines which the creation of a first save writes, from a store made
    /// unused again. They are the same for a save which also adds a report.
    fn created_lines(&self) -> Written {
        self.forget();
        with_protected_writing(
            &self.config,
            &self.profile,
            WritingAccess::Write,
            report_store::prepare_first,
        )
        .unwrap();
        let record = fs::read(self.control(RECORD)).unwrap();
        let mut lines = record[self.unused.len()..].split_inclusive(|byte| *byte == b'\n');
        Written {
            marker: fs::read(self.control(SPENT)).unwrap(),
            reserved: lines.next().unwrap().to_vec(),
            complete: lines.next().unwrap().to_vec(),
        }
    }

    /// The questions of a visit before which a file of the store has grown
    /// or appeared: a visit which ends there leaves each different state.
    fn writes_seen_by(&self, visit: impl FnOnce(&dyn Fn() -> bool)) -> Vec<usize> {
        let asked = Cell::new(0);
        let seen = RefCell::new(Vec::<(usize, [Option<u64>; 4])>::new());
        visit(&|| {
            let shape = self
                .files()
                .map(|path| fs::metadata(path).ok().map(|file| file.len()));
            let mut seen = seen.borrow_mut();
            if seen.last().is_none_or(|(_, last)| *last != shape) {
                seen.push((asked.get(), shape));
            }
            asked.set(asked.get() + 1);
            true
        });
        seen.into_inner()
            .into_iter()
            .map(|(question, _)| question)
            .collect()
    }

    fn pair(&self) -> [PathBuf; 2] {
        [self.writing.join(MAIN), self.writing.join(JOURNAL)]
    }

    /// Write both files back in place: the same objects with these bytes.
    fn put(&self, bytes: &Pair) {
        for (path, bytes) in self.pair().iter().zip(bytes) {
            fs::write(path, bytes).unwrap();
        }
    }

    /// What a process which is killed during `save` can leave: both files as
    /// they are at the questions which SQLite asks. Pairs which differ only
    /// inside pages of the same kind of stop are taken once, with the number
    /// of the first question which saw them.
    fn left_by_a_kill(&self, save: impl FnOnce()) -> Vec<(usize, Pair)> {
        let found = Rc::new(RefCell::new(Vec::<(usize, Pair)>::new()));
        let (kept, paths) = (Rc::clone(&found), self.pair());
        let before = fs::read(&paths[0]).unwrap_or_default();
        let asked = Cell::new(0);
        let copy: Rc<dyn Fn()> = Rc::new(move || {
            let pair = paths.clone().map(|path| fs::read(path).unwrap_or_default());
            let mut kept = kept.borrow_mut();
            if kept
                .iter()
                .all(|(_, known)| kind_of(known, &before) != kind_of(&pair, &before))
            {
                kept.push((asked.get(), pair));
            }
            asked.set(asked.get() + 1);
        });
        let (_, allowed) = route_checks::answer_to_a_change(
            Between::RouteAndOwnFacts,
            move || at_each_question(copy),
            save,
        );
        assert!(allowed, "copying the files disturbed the save");
        found.take()
    }
}

type Pair = [Vec<u8>; 2];

/// What decides how a pair is judged: both lengths, the header of the journal
/// and whether the database still has the bytes from before the save.
fn kind_of<'a>(pair: &'a Pair, before: &[u8]) -> (usize, usize, &'a [u8], bool) {
    let [main, journal] = pair;
    let header = &journal[..journal.len().min(12)];
    (main.len(), journal.len(), header, main == before)
}

/// Copy now and wait for the next question.
fn at_each_question(copy: Rc<dyn Fn()>) {
    copy();
    route_checks::change_at(Between::RouteAndOwnFacts, move || at_each_question(copy));
}

impl Open {
    fn run(
        &self,
        callback: impl FnOnce(
            &HeldSavedGoal<'_>,
            &OwnedPosting,
            &OriginalPosting,
            &dyn HeldApplicantSelection,
        ) -> Result<String, Unavailable>,
    ) -> Result<Value, Unavailable> {
        let body = self.entries.with_original_history_authority(
            &self.caller,
            self.child,
            &self.authority,
            callback,
        )?;
        Ok(serde_json::from_str(&body).unwrap())
    }

    fn read(&self) -> Value {
        self.run(read_personal_report).expect("the page answers")
    }

    fn recover(&self, action: RecoveryAction) -> Value {
        self.run(|held, posting, original, selected| {
            recover_personal_reports(held, posting, original, selected, action)
        })
        .expect("the action answers")
    }

    fn offer(&self) -> Result<Value, Unavailable> {
        self.run(offer_personal_report)
    }

    fn request(&self) -> ReportRequest {
        let offer = self.offer().expect("a new report is offered");
        serde_json::from_value(json!({
            "requestId": offer["requestId"],
            "reportedChannel": "email",
            "applicationDate": "2024-02-29",
        }))
        .unwrap()
    }

    fn save(&self, request: &ReportRequest) -> Result<Value, Unavailable> {
        self.run(|held, posting, original, selected| {
            save_personal_report(held, posting, original, selected, request)
        })
    }

    fn report_once(&self) {
        let request = self.request();
        let saved = self.save(&request).expect("one report is saved");
        assert!(saved["kind"] == "committed_original");
    }

    fn recovery(&self, save: &Value, consent: Option<&Value>) -> Result<Value, Unavailable> {
        let mut input = json!({"entry": self.child, "saveNumber": save["saveNumber"], "request": {
            "requestId": save["requestId"],
            "reportedChannel": save["reportedChannel"],
            "applicationDate": save["applicationDate"],
        }});
        let action = if let Some(consent) = consent {
            input["consentId"] = consent.clone();
            ReportRecovery::Retry(serde_json::from_value(input).unwrap())
        } else {
            ReportRecovery::Prepare(serde_json::from_value(input).unwrap())
        };
        self.run(|held, posting, original, selected| {
            recover_original(held, posting, original, selected, &action)
        })
    }
}

fn state(view: &Value) -> Option<&str> {
    (view["kind"] == "stopped").then(|| view["state"].as_str().unwrap())
}

fn assert_empty(view: &Value) {
    assert!(view["kind"] == "available" && view["newReport"] == "offered");
    assert!(view["originals"].as_array().unwrap().is_empty());
    assert!(view["reports"].as_array().unwrap().is_empty());
}

/// A name beside the file which no other file of the store takes.
fn aside(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap().to_os_string();
    name.push(".away");
    path.with_file_name(name)
}

fn cut_to(path: &Path, length: usize) {
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(length as u64)
        .unwrap();
}

struct Written {
    marker: Vec<u8>,
    reserved: Vec<u8>,
    complete: Vec<u8>,
}

/// Places at which a written line may end: nothing, its first byte, inside the
/// device number of each object it adds, about halfway and just before its end.
fn cuts(line: &[u8], added: &[&str]) -> Vec<usize> {
    let mut cuts = vec![0, 1, line.len() / 2, line.len() - 1];
    for object in added {
        let key = format!("\"{object}\":{{\"device\":");
        let digits = line
            .windows(key.len())
            .position(|found| found == key.as_bytes())
            .unwrap()
            + key.len();
        cuts.extend([digits, digits + 1]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts
}

/// A visit which ends after `questions` of the questions it is asked.
fn ends_after(questions: usize) -> impl Fn() -> bool {
    let asked = Cell::new(0);
    move || {
        asked.set(asked.get() + 1);
        asked.get() <= questions
    }
}

/// Create the store as a first save does. The posting is needed for the
/// tables, which the action writes the same way.
fn create(open: &Open, visit: &dyn Fn() -> bool) -> bool {
    open.run(|held, posting, _, selected| {
        with_report_owner(selected, WritingAccess::Write, |owner| {
            let live = || visit() && held.current();
            report_store::prepare_first_then(owner, &live, |pair, custody| {
                matches!(
                    initialize_original(pair.write()?, custody, held, posting),
                    private_sqlite::PreparedPairResult::CommittedCandidate(())
                )
                .then_some(())
                .ok_or(Unconfirmed)
            })?;
            serialized(())
        })
    })
    .is_ok()
}

/// The completion of a creation, without the tables.
fn complete(open: &Open, visit: &dyn Fn() -> bool) -> bool {
    open.run(|held, _, _, selected| {
        with_report_owner(selected, WritingAccess::Write, |owner| {
            let live = || visit() && held.current();
            report_store::complete_first_then(owner, &live, |_, _| Ok(()))?;
            serialized(())
        })
    })
    .is_ok()
}

#[test]
#[ignore = "needs an isolated account"]
fn report_set_up_completes_every_stop_of_a_first_save() {
    let account = Account::enroll();
    let (_, view) = account.page();
    assert_empty(&view);

    // A visit which ends during the creation, before each of its writes.
    account.forget();
    let open = account.open();
    let stops = account.writes_seen_by(|visit| assert!(create(&open, visit)));
    assert!(stops.len() > 5, "too few stops were found");
    for questions in stops {
        account.forget();
        assert!(!create(&account.open(), &ends_after(questions)));
        let _restarted = renumbered_disk::restart();
        // A visit which ended before the first write leaves a store which reads.
        match state(&account.page().1) {
            Some(SET_UP) => account.complete_and_use(),
            None => {}
            _ => panic!("a stopped first save was not offered set up"),
        }
    }

    // Lines written in part, each made from a finished first save in place. A
    // new marker has other identifiers, so its lines are measured each time.
    for index in 0.. {
        let written = account.created_lines();
        let cuts = cuts(&written.marker, &["marker"]);
        let cut = cuts.get(index).copied().unwrap_or(written.marker.len());
        cut_to(&account.control(RECORD), account.unused.len());
        cut_to(&account.control(SPENT), cut);
        fs::remove_file(account.writing.join(MAIN)).unwrap();
        fs::remove_file(account.writing.join(JOURNAL)).unwrap();
        let _restarted = renumbered_disk::restart();
        account.complete_and_use();
        if index >= cuts.len() {
            break;
        }
    }
    for index in 0.. {
        let written = account.created_lines();
        let Some(cut) = cuts(&written.reserved, &["spent"]).get(index).copied() else {
            break;
        };
        cut_to(&account.control(RECORD), account.unused.len() + cut);
        fs::remove_file(account.writing.join(MAIN)).unwrap();
        fs::remove_file(account.writing.join(JOURNAL)).unwrap();
        let _restarted = renumbered_disk::restart();
        account.complete_and_use();
    }
    for index in 0.. {
        let written = account.created_lines();
        let Some(cut) = cuts(&written.complete, &["main", "journal"])
            .get(index)
            .copied()
        else {
            break;
        };
        cut_to(
            &account.control(RECORD),
            account.unused.len() + written.reserved.len() + cut,
        );
        cut_to(&account.writing.join(MAIN), 0);
        cut_to(&account.writing.join(JOURNAL), 0);
        let _restarted = renumbered_disk::restart();
        account.complete_and_use();
    }

    // A reservation beside one or no file.
    for keep in [None, Some(MAIN), Some(JOURNAL)] {
        let written = account.created_lines();
        cut_to(
            &account.control(RECORD),
            account.unused.len() + written.reserved.len(),
        );
        for leaf in [MAIN, JOURNAL] {
            if keep == Some(leaf) {
                cut_to(&account.writing.join(leaf), 0);
            } else {
                fs::remove_file(account.writing.join(leaf)).unwrap();
            }
        }
        account.complete_and_use();
    }

    // The action itself stops after each of its writes and is then repeated.
    let reserve_with_a_cut_marker = || {
        account.created_lines();
        cut_to(&account.control(RECORD), account.unused.len());
        cut_to(&account.control(SPENT), 1);
        fs::remove_file(account.writing.join(MAIN)).unwrap();
        fs::remove_file(account.writing.join(JOURNAL)).unwrap();
    };
    for writes in 1.. {
        reserve_with_a_cut_marker();
        let open = account.open();
        stopped_first_save::interruption::after(writes);
        let view = open.recover(RecoveryAction::SetUp);
        stopped_first_save::interruption::after(usize::MAX);
        if state(&view).is_none() {
            assert!(writes > 3, "too few writes were stopped");
            break;
        }
        assert!(writes < 20, "the action never finished");
        account.complete_and_use();
    }

    // The posting is lost while the action completes the creation.
    reserve_with_a_cut_marker();
    let open = account.open();
    let stops = account.writes_seen_by(|visit| assert!(complete(&open, visit)));
    for questions in stops {
        reserve_with_a_cut_marker();
        assert!(!complete(&account.open(), &ends_after(questions)));
        assert!(
            state(&account.page().1) == Some(SET_UP),
            "a lost posting left no set up"
        );
    }
    account.complete_and_use();
    println!("\nKAREERO_REPORT_STOPPED_CHECK report_set_up_completes_every_stop_of_a_first_save");
}

#[test]
#[ignore = "needs an isolated account"]
fn report_set_up_completes_a_stopped_first_transaction() {
    let account = Account::enroll();
    // A process which is killed during the first save.
    account.forget();
    let open = account.open();
    let request = open.request();
    let left = account.left_by_a_kill(|| assert!(open.save(&request).is_ok()));
    assert!(left.len() > 3, "too few stops were reached");
    for (_, pair) in &left {
        account.put(pair);
        let _restarted = renumbered_disk::restart();
        let (_, view) = account.page();
        match state(&view) {
            Some(SET_UP) => account.complete_and_use(),
            // A later step was stopped: the first one is committed.
            Some(FINISH) => assert_empty_after_finish(&account),
            None => assert!(view["kind"] == "available"),
            _ => panic!("a killed first save left a store which is not offered anything"),
        }
    }

    // The posting is lost at the same moments, and the store rolls back.
    let mut rolled_back = false;
    for (question, _) in &left {
        account.forget();
        let open = account.open();
        let request = open.request();
        let (_, allowed) = route_checks::answer_to_a_later_change(
            *question,
            Between::RouteAndOwnFacts,
            pass_a_journal_by(&account.profile, "goals.sqlite3"),
            || open.save(&request),
        );
        assert!(!allowed, "a lost posting was accepted");
        let (_, view) = account.page();
        match state(&view) {
            Some(SET_UP) => {
                let journal = fs::metadata(account.writing.join(JOURNAL)).unwrap().len();
                rolled_back |=
                    journal > 0 && fs::metadata(account.writing.join(MAIN)).unwrap().len() == 0;
                account.complete_and_use();
            }
            Some(FINISH) => assert_empty_after_finish(&account),
            None => assert!(view["kind"] == "available"),
            Some(other) => panic!("a lost posting left the state {other}"),
        }
    }
    assert!(rolled_back, "no first transaction was rolled back");

    // A cleared journal which kept its one header sector, and one a byte longer.
    for (length, offered) in [(512, SET_UP), (513, "cannot-use")] {
        account.created_lines();
        cut_to(&account.writing.join(MAIN), 0);
        fs::write(account.writing.join(JOURNAL), vec![0; length]).unwrap();
        let (open, view) = account.page();
        assert!(
            state(&view) == Some(offered),
            "a cleared journal was misjudged"
        );
        if offered == SET_UP {
            account.complete_and_use();
        } else {
            let before = account.bytes();
            for action in [RecoveryAction::SetUp, RecoveryAction::Finish] {
                assert!(state(&open.recover(action)) == Some(offered));
            }
            assert!(before == account.bytes(), "a refused action wrote");
        }
    }
    println!("\nKAREERO_REPORT_STOPPED_CHECK report_set_up_completes_a_stopped_first_transaction");
}

/// The first report's own step stopped after the tables were committed.
fn assert_empty_after_finish(account: &Account) {
    let (open, _) = account.page();
    let view = open.recover(RecoveryAction::Finish);
    assert!(view["kind"] == "available" && view["reports"].as_array().unwrap().is_empty());
}

#[test]
#[ignore = "needs an isolated account"]
fn a_stopped_later_report_save_is_finished_only_by_the_person() {
    let account = Account::enroll();
    account.open().report_once();
    let (_, earlier) = account.page();

    // Finish gives back exactly what an undone step leaves behind.
    let finish = |view: &Value| -> Value {
        assert!(state(view) == Some(FINISH), "finish was not offered");
        let open = account.open();
        let before = account.bytes();
        assert!(state(&open.recover(RecoveryAction::SetUp)) == Some(FINISH));
        assert!(open.offer().is_err());
        assert!(
            before == account.bytes(),
            "something else than finish wrote"
        );
        let after = open.recover(RecoveryAction::Finish);
        assert!(after["kind"] == "available");
        assert!(
            after["reports"] == earlier["reports"],
            "an earlier report changed"
        );
        let bytes = account.bytes();
        assert!(open.recover(RecoveryAction::Finish) == account.page().1);
        assert!(bytes == account.bytes(), "a repeated finish wrote");
        after
    };

    let (mut first_step, mut second_step) = (false, None);
    let open = account.open();
    let request = open.request();
    for (_, killed) in account.left_by_a_kill(|| assert!(open.save(&request).is_ok())) {
        account.put(&killed);
        let (_, view) = account.page();
        if state(&view).is_none() {
            continue;
        }
        let after = finish(&view);
        let originals = after["originals"].as_array().unwrap();
        if originals.len() == 1 {
            // The first step was undone: the report is entered again.
            first_step = true;
            assert!(after == earlier);
            account.open().report_once();
        } else {
            let original = &originals[1];
            assert!(original["state"] == "unconfirmed" && original["receipt"].is_null());
            assert!(original["reportedChannel"] == "email");
            assert!(original["applicationDate"] == "2024-02-29");
            assert!(
                after.get("newReport").is_none(),
                "a second report was offered"
            );
            assert!(account.open().offer().is_err());
            second_step = Some(killed);
        }
    }
    assert!(first_step, "the first step was never stopped");
    let killed = second_step.expect("the second step was never stopped");

    // The kept original save is resolved and retried, and recorded once.
    let kept = |account: &Account| {
        account.put(&killed);
        let after = account.open().recover(RecoveryAction::Finish);
        after["originals"][1].clone()
    };
    let retry = |open: &Open, original: &Value| {
        let offer = open.recovery(original, None).unwrap();
        assert!(offer["kind"] == "retry_offered");
        offer["consentId"].clone()
    };
    let recorded_once = |account: &Account| {
        let (_, view) = account.page();
        assert!(view["reports"].as_array().unwrap().len() == 2);
        assert!(view["originals"].as_array().unwrap().len() == 2);
        assert!(view["originals"][1]["state"] == "committed_original");
        assert!(view["newReport"] == "offered");
    };
    let original = kept(&account);

    // A deliberate retry which stops is finished and repeated the same way.
    let open = account.open();
    let consent = retry(&open, &original);
    let left = account.left_by_a_kill(|| {
        let saved = open.recovery(&original, Some(&consent));
        assert!(saved.unwrap()["kind"] == "committed_original");
    });
    recorded_once(&account);
    let mut stopped_retry = false;
    for (_, killed) in left {
        account.put(&killed);
        let (_, view) = account.page();
        if state(&view).is_none() {
            continue;
        }
        stopped_retry = true;
        let after = finish(&view);
        let save = &after["originals"][1];
        assert!(save["requestId"] == original["requestId"] && save["receipt"].is_null());
        assert!(save["reportedChannel"] == "email");
        assert!(save["applicationDate"] == "2024-02-29");
        assert!(after.get("newReport").is_none());
        let open = account.open();
        let consent = retry(&open, save);
        let saved = open.recovery(save, Some(&consent)).unwrap();
        assert!(saved["kind"] == "committed_original");
        recorded_once(&account);
    }
    assert!(stopped_retry, "the retry was never stopped");
    println!(
        "\nKAREERO_REPORT_STOPPED_CHECK a_stopped_later_report_save_is_finished_only_by_the_person"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn report_set_up_is_never_offered_for_a_store_it_cannot_prove() {
    let account = Account::enroll();
    // Neither action changes a byte, and the page says the same again.
    let refused = |expected: Option<&str>| {
        let (open, view) = account.page();
        assert!(state(&view) == expected, "the wrong state was shown");
        let before = account.bytes();
        for action in [RecoveryAction::SetUp, RecoveryAction::Finish] {
            assert!(open.recover(action) == view);
        }
        assert!(before == account.bytes(), "a refused action wrote");
    };
    account.open().report_once();
    refused(None);

    // A database emptied in place after a second save may leave the journal as
    // the last copy of the reports.
    account.open().report_once();
    let main = account.writing.join(MAIN);
    let journal = account.writing.join(JOURNAL);
    assert!(fs::metadata(&journal).unwrap().len() > 512);
    let kept = [&main, &journal].map(|path| fs::read(path).unwrap());
    cut_to(&main, 0);
    refused(Some("cannot-use"));
    assert!(fs::read(&journal).unwrap() == kept[1]);
    fs::write(&main, &kept[0]).unwrap();

    // Each file or the owner record missing, and a file of another object.
    for path in account.files() {
        let away = aside(&path);
        fs::rename(&path, &away).unwrap();
        refused(Some("cannot-use"));
        fs::copy(&away, &path).unwrap();
        refused(Some("cannot-use"));
        fs::remove_file(&path).unwrap();
        fs::hard_link(&away, &path).unwrap();
        refused(Some("cannot-use"));
        fs::remove_file(&path).unwrap();
        fs::rename(&away, &path).unwrap();
        refused(None);
    }

    // No owner record, marker, database and journal.
    let originals = account.files();
    for path in &originals {
        fs::rename(path, aside(path)).unwrap();
    }
    refused(Some("no-storage"));
    for path in &originals {
        fs::rename(aside(path), path).unwrap();
    }
    refused(None);
    println!(
        "\nKAREERO_REPORT_STOPPED_CHECK report_set_up_is_never_offered_for_a_store_it_cannot_prove"
    );
}
