//! A browser form keeps its job reserved from filling until the person says that
//! they did not submit it. Every case runs on one saved job.

use super::super::{
    application_ways::{Browser, Form, Listed, SavedPacket, describe},
    companion_application::{self as ledger, RequestBinding},
    delivery_reports::Answer,
    history,
    store::Store,
    types::Result,
};
use crate::{
    reviewed_application::{
        self as delivery, Approval, Choice, Reported, ReviewedApplication, Selection, WitnessedForm,
    },
    vacancy_assessment::EvidenceSource,
};
use std::path::Path;
use uuid::Uuid;

struct Job<'a> {
    root: &'a Path,
    selection: &'a Selection,
    form: &'a WitnessedForm,
    choices: &'a dyn Fn() -> Vec<Choice>,
    source: EvidenceSource,
}

struct Filled {
    application: ReviewedApplication,
    form: WitnessedForm,
    attempt: Uuid,
    review_digest: String,
}

impl Job<'_> {
    fn goal(&self) -> String {
        self.selection.reference.goal_id.to_string()
    }

    /// A review of a form which Chrome has just shown.
    fn review(&self) -> Filled {
        let mut form = self.form.clone();
        form.witness = Uuid::new_v4();
        let application = ReviewedApplication::review(
            self.root,
            self.selection.clone(),
            form.clone(),
            (self.choices)(),
        )
        .unwrap();
        let view = application.view(self.root).unwrap();
        let (attempt, review_digest) = (view.attempt_id, view.review_digest.to_owned());
        Filled {
            application,
            form,
            attempt,
            review_digest,
        }
    }

    fn approval(&self, filled: &Filled) -> Approval {
        Approval {
            request_id: Uuid::new_v4(),
            attempt_id: filled.attempt,
            expected_revision: self.status(filled).revision,
            review_digest: filled.review_digest.clone(),
        }
    }

    /// Fill a reviewed form. With `written` false Chrome acknowledges no field.
    fn fill(&self, written: bool) -> Filled {
        let filled = self.review();
        let status = filled
            .application
            .place(self.root, &filled.form, self.approval(&filled), |_| written)
            .unwrap();
        let state = status.attempt.unwrap().state;
        assert_eq!(
            state,
            ["placement_uncertain", "placed"][usize::from(written)]
        );
        filled
    }

    fn status(&self, filled: &Filled) -> delivery::Status {
        delivery::status(self.root, self.selection.reference.goal_id, filled.attempt).unwrap()
    }

    fn state(&self, filled: &Filled) -> &'static str {
        self.status(filled).attempt.unwrap().state
    }

    fn answered(&self, filled: &Filled) -> Option<Answer> {
        self.status(filled)
            .attempt
            .unwrap()
            .report
            .map(|report| match report {
                Reported::Answered { answer, .. } => answer,
                Reported::Unreadable => panic!("the report cannot be read"),
            })
    }

    fn stop(
        &self,
        filled: &Filled,
        answer: Answer,
    ) -> std::result::Result<&'static str, &'static str> {
        delivery::stop(
            self.root,
            self.selection.reference.goal_id,
            self.approval(filled),
            answer,
        )
        .map(|status| status.attempt.unwrap().state)
        .map_err(|error| error.code)
    }

    fn write<T>(&self, change: impl FnOnce(&rusqlite::Transaction<'_>) -> Result<T>) -> T {
        Store::new(self.root).write_history(change).unwrap()
    }

    fn rows(&self, filled: &Filled) -> i64 {
        self.write(|tx| {
            Ok(tx.query_row(
                "SELECT count(*) FROM submission_sources WHERE attempt=?1",
                [filled.attempt.to_string()],
                |row| row.get(0),
            )?)
        })
    }

    fn answers(&self, filled: &Filled) -> usize {
        self.write(|tx| {
            let wire: String = tx.query_row(
                "SELECT receipt FROM history_requests WHERE operation=?1",
                [format!("application-report:{}", filled.attempt)],
                |row| row.get(0),
            )?;
            let report: serde_json::Value = serde_json::from_str(&wire).unwrap();
            Ok(report["answers"].as_array().unwrap().len())
        })
    }

    fn forget_reservation(&self, filled: &Filled) {
        self.write(|tx| {
            tx.execute(
                "DELETE FROM submission_sources WHERE attempt=?1",
                [filled.attempt.to_string()],
            )?;
            Ok(())
        });
    }

    /// Forget the reservation and the report, so that the next case starts with
    /// a free job.
    fn forget(&self, filled: &Filled) {
        self.forget_reservation(filled);
        self.write(|tx| {
            tx.execute(
                "DELETE FROM history_requests WHERE operation=?1",
                [format!("application-report:{}", filled.attempt)],
            )?;
            Ok(())
        });
    }

    /// Another Gmail send takes the reservation, which the job does not have.
    fn claim_mail(&self) -> String {
        let attempt = Uuid::new_v4().to_string();
        let mut source = self.source.clone();
        source.goal_id = Uuid::new_v4().to_string();
        self.write(|tx| {
            history::claim_application(
                self.root,
                tx,
                &source,
                &attempt,
                history::SubmissionChannel::Mail,
                super::super::employer_exclusions::Contact::FORM,
            )
        });
        attempt
    }

    /// What every send and claim of this job asks, from this goal and another.
    fn refusals(&self) -> [Option<&'static str>; 2] {
        let mut elsewhere = self.source.clone();
        elsewhere.goal_id = Uuid::new_v4().to_string();
        [&self.source, &elsewhere].map(|source| {
            Store::new(self.root)
                .write_history(|tx| {
                    history::check_application(
                        self.root,
                        tx,
                        source,
                        super::super::employer_exclusions::Contact::FORM,
                    )
                })
                .err()
                .map(|error| error.code)
        })
    }

    fn reserved(&self) -> bool {
        let refusals = self.refusals();
        assert!(
            refusals == [None; 2] || refusals == [Some("duplicate_application"); 2],
            "{refusals:?}"
        );
        refusals[0].is_some()
    }

    /// A submission which must be refused before anything is activated.
    fn submission_is_refused(&self, filled: &Filled) {
        assert!(
            filled
                .application
                .submit(self.root, &filled.form, self.approval(filled), |_, _| {
                    panic!("a stopped form was activated")
                })
                .is_err()
        );
    }
}

pub(crate) fn exercise(
    root: &Path,
    selection: &Selection,
    form: &WitnessedForm,
    choices: &dyn Fn() -> Vec<Choice>,
) {
    let source = crate::campaign_document_packet::check(root, &selection.packet.clone().into())
        .unwrap()
        .unwrap()
        .source()
        .clone();
    let job = Job {
        root,
        selection,
        form,
        choices,
        source,
    };
    assert!(!job.reserved());
    a_placement_which_was_not_confirmed(&job);
    a_placed_form_and_a_corrected_answer(&job);
    an_approved_form(&job);
    a_form_of_an_earlier_version(&job);
    a_reported_form_while_a_second_form_holds_the_job(&job);
    a_reported_form_while_a_mail_send_holds_the_job(&job);
    saved_documents_which_cannot_be_read(&job);
    an_unreadable_report(&job);
    a_claimed_submission(&job);
    a_submission_and_a_stop_at_once(&job);
    a_recorded_application_before_an_exclusion(&job);
    #[cfg(target_os = "linux")]
    the_desktop_commands(&job);
}

fn a_placement_which_was_not_confirmed(job: &Job<'_>) {
    let filled = job.fill(false);
    assert_eq!(job.rows(&filled), 1);
    assert!(job.reserved());
    // A second form for this job writes nothing into the page.
    let second = job.review();
    let refused = second
        .application
        .place(job.root, &second.form, job.approval(&second), |_| {
            panic!("a second form was filled in")
        })
        .err()
        .unwrap();
    assert_eq!(refused.code, "duplicate_application");
    ways(job, Form::Filled, true);
    assert_eq!(filled_only(job), [true]);
    assert_eq!(
        job.stop(&filled, Answer::NotSubmitted),
        Ok("placement_stopped")
    );
    assert_eq!(job.rows(&filled), 0);
    assert!(!job.reserved());
    // A stopped form was not sent, so the documents are answered like any others.
    // The posting of this fixture is not one whose page Kareero fills in.
    ways(job, Form::NoneSupported, false);
    job.submission_is_refused(&filled);
}

#[track_caller]
fn ways(job: &Job<'_>, form: Form, recorded: bool) {
    let operation = job.selection.packet.clone().into();
    let answer = describe(job.root, &SavedPacket::Documents { operation }, || {
        Browser::Paired
    })
    .unwrap();
    assert!(answer.form == form);
    assert_eq!(!answer.earlier.applications.is_empty(), recorded);
}

/// For each form named as an earlier application, whether Kareero did not submit
/// it, so that Today does not list it.
fn filled_only(job: &Job<'_>) -> Vec<bool> {
    let operation = job.selection.packet.clone().into();
    describe(job.root, &SavedPacket::Documents { operation }, || {
        Browser::Paired
    })
    .unwrap()
    .earlier
    .applications
    .iter()
    .filter_map(|listed| match listed {
        Listed::FormPage { filled_only, .. } => Some(*filled_only),
        _ => None,
    })
    .collect()
}

/// What the list under Today, Applications says that the person reported, for
/// each browser form which it names.
fn listed_reports(job: &Job<'_>) -> Vec<serde_json::Value> {
    crate::goal_agent::sent_applications::read(job.root)
        .unwrap()
        .applications
        .iter()
        .map(|row| serde_json::to_value(row).unwrap())
        .filter(|row| row["listed"] == "form_page")
        .map(|row| row["reported"].clone())
        .collect()
}

fn a_placed_form_and_a_corrected_answer(job: &Job<'_>) {
    let filled = job.fill(true);
    assert_eq!(job.answered(&filled), None);
    assert!(listed_reports(job).is_empty());
    assert_eq!(job.stop(&filled, Answer::Submitted), Ok("uncertain"));
    assert_eq!(listed_reports(job), ["submitted"]);
    assert_eq!(
        (job.rows(&filled), job.answered(&filled)),
        (1, Some(Answer::Submitted))
    );
    assert!(job.reserved());
    ways(job, Form::AttemptRecorded, true);
    assert_eq!(filled_only(job), [false]);
    job.submission_is_refused(&filled);
    assert_eq!(job.stop(&filled, Answer::Submitted), Ok("uncertain"));
    assert_eq!(job.answers(&filled), 1);
    assert_eq!(job.stop(&filled, Answer::NotSure), Ok("uncertain"));
    assert_eq!((job.answers(&filled), job.rows(&filled)), (2, 1));
    assert_eq!(listed_reports(job), ["not_sure"]);
    assert_eq!(job.stop(&filled, Answer::NotSubmitted), Ok("stopped"));
    assert!(listed_reports(job).is_empty());
    assert_eq!((job.answers(&filled), job.rows(&filled)), (3, 0));
    assert_eq!(job.answered(&filled), Some(Answer::NotSubmitted));
    assert!(!job.reserved());
    for answer in [Answer::NotSubmitted, Answer::Submitted, Answer::NotSure] {
        assert_eq!(job.stop(&filled, answer), Err("mandate_unavailable"));
    }
    assert_eq!(job.answers(&filled), 3);
}

fn an_approved_form(job: &Job<'_>) {
    let filled = job.fill(true);
    let goal = job.goal();
    let binding = ledger::status(job.root, &goal, filled.attempt)
        .unwrap()
        .receipt
        .unwrap()
        .binding;
    let request = RequestBinding::from(job.approval(&filled));
    ledger::approve(job.root, &goal, &request, binding.clone()).unwrap();
    assert_eq!(job.state(&filled), "approved");
    assert_eq!(job.stop(&filled, Answer::NotSure), Ok("uncertain"));
    assert!(job.reserved());
    let claim = RequestBinding::from(job.approval(&filled));
    let refused = ledger::claim(job.root, &goal, &claim, || Ok(binding)).unwrap_err();
    assert_eq!(refused.code, "mandate_unavailable");
    assert_eq!(job.stop(&filled, Answer::NotSubmitted), Ok("stopped"));
    assert!(!job.reserved());
}

fn a_form_of_an_earlier_version(job: &Job<'_>) {
    for (answer, state) in [
        (Answer::Submitted, "uncertain"),
        (Answer::NotSubmitted, "stopped"),
    ] {
        let filled = job.fill(true);
        // Earlier versions reserved the job at submission only.
        job.forget_reservation(&filled);
        assert!(!job.reserved());
        assert_eq!(job.stop(&filled, answer), Ok(state));
        assert_eq!(job.rows(&filled), i64::from(answer == Answer::Submitted));
        assert_eq!(job.reserved(), answer == Answer::Submitted);
        job.forget(&filled);
    }
}

fn a_reported_form_while_a_second_form_holds_the_job(job: &Job<'_>) {
    let earlier = job.fill(true);
    job.forget_reservation(&earlier);
    let second = job.fill(true);
    assert_eq!(job.stop(&earlier, Answer::Submitted), Ok("uncertain"));
    assert_eq!((job.rows(&earlier), job.rows(&second)), (0, 1));
    // The second form may have been submitted by nobody; it stays unsubmitted.
    job.submission_is_refused(&second);
    assert_eq!(job.stop(&second, Answer::NotSubmitted), Ok("stopped"));
    assert_eq!(job.rows(&second), 0);
    assert!(job.reserved());
    ways(job, Form::AttemptRecorded, true);
    assert_eq!(job.stop(&earlier, Answer::NotSubmitted), Ok("stopped"));
    assert!(!job.reserved());
    job.forget(&earlier);
}

fn a_reported_form_while_a_mail_send_holds_the_job(job: &Job<'_>) {
    let earlier = job.fill(true);
    job.forget_reservation(&earlier);
    let mail = job.claim_mail();
    assert_eq!(job.stop(&earlier, Answer::NotSure), Ok("uncertain"));
    assert_eq!(job.rows(&earlier), 0);
    // The email was proved not sent; the form may still have been.
    job.write(|tx| history::settle_mail(tx, &mail, false));
    assert!(job.reserved());
    job.forget(&earlier);
    assert!(!job.reserved());
}

/// A form with its reservation is stopped without its saved documents; one
/// without a reservation needs them to name the job.
fn saved_documents_which_cannot_be_read(job: &Job<'_>) {
    let reserved = job.fill(true);
    let saved = job.root.join("campaign-document-packets.sqlite3");
    let away = job.root.join("documents-away");
    std::fs::rename(&saved, &away).unwrap();
    std::fs::create_dir(&saved).unwrap();
    assert_eq!(job.stop(&reserved, Answer::Submitted), Ok("uncertain"));
    assert_eq!(job.rows(&reserved), 1);
    job.forget_reservation(&reserved);
    // The report alone keeps the job.
    std::fs::remove_dir(&saved).unwrap();
    std::fs::rename(&away, &saved).unwrap();
    assert!(job.reserved());
    job.forget(&reserved);

    let earlier = job.fill(true);
    job.forget_reservation(&earlier);
    std::fs::rename(&saved, &away).unwrap();
    std::fs::create_dir(&saved).unwrap();
    assert_eq!(
        job.stop(&earlier, Answer::Submitted),
        Err("store_unavailable")
    );
    std::fs::remove_dir(&saved).unwrap();
    std::fs::rename(&away, &saved).unwrap();
    assert_eq!(job.state(&earlier), "placed");
    assert_eq!(job.stop(&earlier, Answer::NotSubmitted), Ok("stopped"));
    job.forget(&earlier);
}

fn an_unreadable_report(job: &Job<'_>) {
    let filled = job.fill(true);
    assert_eq!(job.stop(&filled, Answer::Submitted), Ok("uncertain"));
    job.write(|tx| {
        tx.execute(
            "UPDATE history_requests SET digest=?2 WHERE operation=?1",
            [
                format!("application-report:{}", filled.attempt),
                "0".repeat(64),
            ],
        )?;
        Ok(())
    });
    let report = job.status(&filled).attempt.unwrap().report;
    assert!(matches!(report, Some(Reported::Unreadable)));
    // The latest form comes first; those before it lost their reports to this test.
    assert_eq!(listed_reports(job)[0], "unreadable");
    assert_eq!(
        job.stop(&filled, Answer::NotSubmitted),
        Err("mandate_unavailable")
    );
    assert_eq!((job.state(&filled), job.rows(&filled)), ("uncertain", 1));
    // The damaged report still names its job.
    job.forget_reservation(&filled);
    assert!(job.reserved());
    job.forget(&filled);
}

fn a_claimed_submission(job: &Job<'_>) {
    let filled = job.fill(true);
    let status = filled
        .application
        .submit(job.root, &filled.form, job.approval(&filled), |_, _| None)
        .unwrap();
    assert_eq!(status.attempt.unwrap().state, "uncertain");
    for answer in [Answer::NotSubmitted, Answer::Submitted, Answer::NotSure] {
        assert_eq!(job.stop(&filled, answer), Err("mandate_unavailable"));
    }
    assert_eq!(job.answered(&filled), None);
    assert_eq!((job.state(&filled), job.rows(&filled)), ("uncertain", 1));
    job.forget_reservation(&filled);
}

/// Where a record is claimed, by every way, an application which is recorded is
/// named before an exclusion. The exclusion still stops the job which has none,
/// and the submission of the form which holds its own reservation.
fn a_recorded_application_before_an_exclusion(job: &Job<'_>) {
    let goal = job.selection.reference.goal_id;
    let exclude = || super::exclude_employer_of(job.root, goal, job.source.vacancy_id.as_str());
    let mail = || {
        Store::new(job.root)
            .write_history(|tx| {
                history::claim_application(
                    job.root,
                    tx,
                    &job.source,
                    &Uuid::new_v4().to_string(),
                    history::SubmissionChannel::Mail,
                    super::super::employer_exclusions::Contact::FORM,
                )
                .map(|_| ())
            })
            .err()
            .map(|error| error.code)
    };
    let portal = || {
        history::claim_portal(job.root, &job.source, &Uuid::new_v4().to_string())
            .err()
            .map(|error| error.code)
    };
    let submission = |attempt: Uuid| {
        Store::new(job.root)
            .write_history(|tx| {
                history::claim_filled_form(job.root, tx, &job.source, &attempt.to_string())
            })
            .err()
            .map(|error| error.code)
    };

    let excluded = exclude();
    let stopped = Some("employer_excluded");
    // From another goal the saved job names no employer, which asks as well.
    assert_eq!(job.refusals(), [stopped, Some("employer_unknown")]);
    assert_eq!([mail(), portal()], [stopped; 2]);
    super::allow_employer_again(job.root, goal, excluded);

    let filled = job.fill(true);
    let excluded = exclude();
    let recorded = Some("duplicate_application");
    assert_eq!(job.refusals(), [recorded; 2]);
    assert_eq!([mail(), portal()], [recorded; 2]);
    assert_eq!(submission(Uuid::new_v4()), recorded);
    assert_eq!(submission(filled.attempt), stopped);
    super::allow_employer_again(job.root, goal, excluded);
    job.stop(&filled, Answer::NotSubmitted).unwrap();
    assert!(!job.reserved());
}

fn a_submission_and_a_stop_at_once(job: &Job<'_>) {
    for _ in 0..4 {
        let filled = job.fill(true);
        let (submission, stop) = (job.approval(&filled), job.approval(&filled));
        let (root, goal) = (job.root, job.selection.reference.goal_id);
        let mut activated = false;
        let stopped = std::thread::scope(|scope| {
            let stopping =
                scope.spawn(|| delivery::stop(root, goal, stop, Answer::NotSubmitted).is_ok());
            let _ = filled
                .application
                .submit(root, &filled.form, submission, |_, _| {
                    activated = true;
                    None
                });
            stopping.join().unwrap()
        });
        assert!(!(stopped && activated), "a stopped form was also submitted");
        if stopped {
            assert_eq!((job.state(&filled), job.rows(&filled)), ("stopped", 0));
        } else {
            assert_eq!(job.rows(&filled), 1);
        }
        job.forget_reservation(&filled);
        // A form neither stopped nor submitted stays, and is stopped now.
        if !stopped && !activated {
            job.stop(&filled, Answer::NotSubmitted).unwrap();
        }
    }
}

#[cfg(target_os = "linux")]
fn the_desktop_commands(job: &Job<'_>) {
    use crate::companion_delivery_commands::command;
    let filled = job.fill(true);
    let session = command(
        job.root,
        "get_companion_application_session",
        serde_json::Value::Null,
    )
    .unwrap();
    assert_eq!(session, serde_json::json!({"busy":false,"open":null}));
    let approval = job.approval(&filled);
    let stopped = command(
        job.root,
        "stop_companion_application",
        serde_json::json!({
            "goalId": job.goal(), "answer": "not_submitted", "approval": approval,
        }),
    )
    .unwrap();
    assert_eq!(stopped["attempt"]["state"], "stopped");
    assert_eq!(stopped["attempt"]["report"]["state"], "answered");
    assert_eq!(stopped["attempt"]["report"]["answer"], "not_submitted");
    assert!(!job.reserved());
}
