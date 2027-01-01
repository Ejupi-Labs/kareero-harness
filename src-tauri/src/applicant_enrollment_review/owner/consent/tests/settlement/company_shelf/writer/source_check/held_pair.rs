//! Each fact which a company page read or write holds refuses in the answer
//! of SQLite during which it changes.
use super::*;
use crate::{
    applicant_enrollment_bootstrap::linux::{
        anchor::{
            ApplicationHistoryWrite, DraftWrite, HeldCompanyPrioritiesOwner, HeldWritingOwner,
            PriorityWrite, ReviewedPageReader, WritingAccess,
            route_checks::{self, Between, Waits},
        },
        company_shelf::{
            application_history::{
                self, Answer, EventKind, Read as HistoryRead, Request as EventRequest,
            },
            follow::read_verified_employer,
            open_application::{self, Document},
            priorities::{Basis, Snapshot},
            with_verified_employer,
        },
    },
    company_priorities::Change,
    saved_goal_entries::{
        ApplicantAuthority, ApplicantPurpose, CompanyWritingRoot, Unavailable, VisitCheck,
    },
};
use std::{io::Write, path::Path, rc::Rc};

const DATABASE: &str = "followed-companies.sqlite3";
const JOURNAL: &str = "followed-companies.sqlite3-journal";

/// What can change while one question of SQLite is answered.
#[derive(Clone, Copy, Debug)]
enum Changes {
    LongerDatabase,
    JournalMovedAwayAndBack,
    VisitEnds,
    ReviewEnds,
}

const HELD_FILES_AND_VISIT: [Changes; 3] = [
    Changes::LongerDatabase,
    Changes::JournalMovedAwayAndBack,
    Changes::VisitEnds,
];

struct Held<'a> {
    fixture: &'a OriginalSourceFixture,
    issuer: FirstApplicantAuthority,
    away: PathBuf,
    visit: Rc<Cell<bool>>,
    review: Rc<Cell<bool>>,
}

type Root<'a> = CompanyWritingRoot<'a>;

impl Held<'_> {
    fn location(&self) -> &Path {
        &self.fixture.location
    }

    fn writing<T>(
        &self,
        access: WritingAccess,
        run: impl FnOnce(&Root<'_>, &HeldWritingOwner<'_>) -> T,
    ) -> T {
        let (mut run, mut output) = (Some(run), None);
        // A change can keep the hold from closing. Only `run` counts.
        let _ = self.issuer.with_purpose_hold(
            ApplicantPurpose::OpenApplication,
            self.location(),
            self.fixture.original.goal(),
            &mut |held| {
                let root = held.company_writing_root().ok_or(Unavailable)?;
                held.with_open_application_owner(access, &mut |owner| {
                    output = run.take().map(|run| run(root, owner));
                    Ok(())
                })
            },
        );
        output.expect("the writing owner was lent")
    }

    fn priorities<T>(
        &self,
        access: WritingAccess,
        run: impl FnOnce(&Root<'_>, &HeldCompanyPrioritiesOwner<'_>) -> T,
    ) -> T {
        let (mut run, mut output) = (Some(run), None);
        let _ = self.issuer.with_purpose_hold(
            ApplicantPurpose::CompanyPriorities,
            self.location(),
            self.fixture.original.goal(),
            &mut |held| {
                let root = held.company_writing_root().ok_or(Unavailable)?;
                held.with_company_priorities_owner(access, &mut |owner| {
                    output = run.take().map(|run| run(root, owner));
                    Ok(())
                })
            },
        );
        output.expect("the priorities owner was lent")
    }

    fn shown(&self) -> impl VisitCheck + 'static {
        let visit = Rc::clone(&self.visit);
        move || visit.get()
    }

    fn reviewed(&self) -> impl VisitCheck + 'static {
        let review = Rc::clone(&self.review);
        move || review.get()
    }

    /// Make each change at both points of one answer during `run`, which must
    /// be refused in that answer and leave the store as it was. `waits` names
    /// the question.
    fn refuse<T>(
        &self,
        what: &str,
        waits: Waits,
        changes: &[Changes],
        run: impl Fn() -> Result<T, ()>,
    ) {
        let database = self.fixture.pair.join(DATABASE);
        let journal = self.fixture.pair.join(JOURNAL);
        for between in [Between::RouteAndOwnFacts, Between::OwnFactsAndRoute] {
            for change in changes.iter().copied() {
                // The answer which admits a change has handed the contents to
                // SQLite before its last route check, so it cannot see them.
                if matches!(
                    (waits, between, change),
                    (
                        Waits::Admission,
                        Between::OwnFactsAndRoute,
                        Changes::LongerDatabase
                    )
                ) {
                    continue;
                }
                let before = self.fixture.store();
                let (ends, moved, away, longer) = (
                    match change {
                        Changes::ReviewEnds => Rc::clone(&self.review),
                        _ => Rc::clone(&self.visit),
                    },
                    journal.clone(),
                    self.away.clone(),
                    database.clone(),
                );
                let (outcome, allowed) = route_checks::answer_to_a_change_of(
                    waits,
                    between,
                    move || match change {
                        Changes::LongerDatabase => fs::OpenOptions::new()
                            .append(true)
                            .open(longer)
                            .unwrap()
                            .write_all(b" ")
                            .unwrap(),
                        Changes::JournalMovedAwayAndBack => {
                            fs::rename(&moved, &away).unwrap();
                            fs::rename(&away, &moved).unwrap();
                        }
                        Changes::VisitEnds | Changes::ReviewEnds => ends.set(false),
                    },
                    &run,
                );
                assert!(!allowed, "{what} accepted {change:?} {between:?} {waits:?}");
                assert!(outcome.is_err(), "{what} went on after {change:?}");
                if matches!(change, Changes::LongerDatabase) {
                    fs::write(&database, &before[0]).unwrap();
                }
                self.visit.set(true);
                self.review.set(true);
                assert_eq!(
                    self.fixture.store(),
                    before,
                    "{what} wrote after {change:?}"
                );
            }
        }
    }

    /// Where the write which `run` makes is, before its first change and at
    /// the question which admits it. `run` must succeed and is then undone,
    /// so that a write from the same state asks in the same order.
    fn write_places<T>(&self, run: impl FnOnce() -> Result<T, ()>) -> [Waits; 2] {
        let before = self.fixture.store();
        let (written, first) = route_checks::first_change(run);
        assert!(written.is_ok(), "the counted write failed");
        for (name, bytes) in [DATABASE, JOURNAL].into_iter().zip(before) {
            fs::write(self.fixture.pair.join(name), bytes).unwrap();
        }
        [Waits::After(first - 1), Waits::Admission]
    }
}

#[test]
#[ignore = "needs an isolated account"]
fn each_fact_of_a_note_editor_refuses_in_its_own_answer() {
    let page = "https://alder.example/works";
    let fixture =
        OriginalSourceFixture::install_page(page, page, Some("Trade register: Synthetic 47"));
    crate::saved_goal_entries::Entries::refuse_each_fact_of_a_note_editor(
        &fixture.location,
        &FirstApplicantAuthority::new(fixture.config.clone()),
        fixture.original.goal(),
        fixture.original.request(),
        &fixture.pair.join(DATABASE),
    );
    println!("\nKAREERO_COMPANY_WRITE_CHECK each_fact_of_a_note_editor_refuses_in_its_own_answer");
}

#[test]
#[ignore = "needs an isolated account"]
fn each_fact_of_a_company_page_save_refuses_in_its_own_answer() {
    let page = "https://alder.example/works";
    let fixture =
        OriginalSourceFixture::install_page(page, page, Some("Trade register: Synthetic 47"));
    crate::saved_goal_entries::Entries::refuse_each_fact_of_a_company_page_save(
        &fixture.location,
        &FirstApplicantAuthority::new(fixture.config.clone()),
        fixture.original.goal(),
        fixture.original.request(),
        &fixture.config,
        &fixture.pair.join(DATABASE),
    );
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK each_fact_of_a_company_page_save_refuses_in_its_own_answer"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn a_shortage_of_file_watches_says_what_was_written() {
    let page = "https://alder.example/works";
    let fixture =
        OriginalSourceFixture::install_page(page, page, Some("Trade register: Synthetic 47"));
    crate::saved_goal_entries::Entries::refuse_file_watches_to_a_draft(
        &fixture.location,
        &FirstApplicantAuthority::new(fixture.config.clone()),
        fixture.original.goal(),
        fixture.original.request(),
        &fixture.pair.join(DATABASE),
    );
    println!("\nKAREERO_COMPANY_WRITE_CHECK a_shortage_of_file_watches_says_what_was_written");
}

#[test]
#[ignore = "needs an isolated account"]
fn a_company_command_which_arrives_during_another_waits_its_turn() {
    let page = "https://alder.example/works";
    let fixture =
        OriginalSourceFixture::install_page(page, page, Some("Trade register: Synthetic 47"));
    crate::saved_goal_entries::Entries::answer_overlapping_company_commands(
        &fixture.location,
        &FirstApplicantAuthority::new(fixture.config.clone()),
        fixture.original.goal(),
        fixture.original.request(),
    );
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK a_company_command_which_arrives_during_another_waits_its_turn"
    );
}

#[test]
#[ignore = "needs an isolated account"]
fn each_fact_of_a_company_page_guard_refuses_in_its_own_answer() {
    // The page names its trade registration, which notes and drafts rely on.
    let page = "https://alder.example/works";
    let fixture =
        OriginalSourceFixture::install_page(page, page, Some("Trade register: Synthetic 47"));
    let goal = fixture.original.goal();
    let (company, detail) = fixture.read(&fixture.original, fixture.receipt);
    let expected = &detail.expected;
    let employer = write_company_follow(
        &fixture.config,
        &fixture.location,
        &fixture.original,
        &|selection, goal| held(&fixture.original, selection, goal),
        |_, _, _| panic!("the previously committed Follow must remain passive"),
        |rows, ready| Ok(read_verified_employer(rows, ready, goal, &company)?.1),
    )
    .unwrap();
    let holds = Held {
        fixture: &fixture,
        issuer: FirstApplicantAuthority::new(fixture.config.clone()),
        away: reserved_child(&fixture.config, &fixture.location).join("journal-away"),
        visit: Rc::new(Cell::new(true)),
        review: Rc::new(Cell::new(true)),
    };
    let document = Document {
        file_version_id: Uuid::new_v4(),
        filename: "cv.pdf".into(),
        format: "pdf".into(),
        content_digest: "a".repeat(64),
    };

    let draft = |head: u32| {
        holds.writing(WritingAccess::Write, |root, owner| {
            let request = open_application::Request {
                request: Uuid::new_v4(),
                expected_head: head,
                document: document.clone(),
                introduction: "I would like to contribute.".into(),
            };
            let outcome = DraftWrite {
                root,
                expected,
                employer: &employer,
                request: &request,
                saved_at: 1_700_000_000,
            }
            .append(
                owner,
                &holds.shown(),
                &holds.reviewed(),
                &Default::default(),
            );
            match outcome {
                Ok(open_application::Append::Saved(_)) => Ok(()),
                _ => Err(()),
            }
        })
    };
    let basis = |known: Option<&Basis>| {
        holds.priorities(WritingAccess::Read, |root, owner| {
            let shown = holds.shown();
            let reader = ReviewedPageReader::of_priorities(owner, &shown);
            Snapshot::read(root, goal, expected, known, &reader).map_err(|_| ())
        })
    };
    let change = Change::decode(
        r#"{"kind":"criteria","criteria":[{"text":"Remote work","team":null,"importance":2}]}"#,
    )
    .unwrap();
    let compare = || {
        let shown = basis(None)?.basis;
        let (request, _) = basis(Some(&shown))?
            .review(&shown, change.clone(), 1_700_000_100)
            .map_err(|_| ())?;
        Ok::<_, ()>(request)
    };
    let prioritise = |request: &_| {
        holds.priorities(WritingAccess::Write, |root, owner| {
            let outcome = PriorityWrite {
                root,
                expected,
                request,
            }
            .append(owner, &holds.shown());
            use crate::applicant_enrollment_bootstrap::linux::company_shelf::priorities::Append;
            match outcome {
                Ok(Append::Saved) => Ok(()),
                _ => Err(()),
            }
        })
    };
    let history = || {
        holds.writing(WritingAccess::Read, |root, owner| {
            let shown = holds.shown();
            let reader = ReviewedPageReader::new(owner, &shown);
            let query = HistoryRead::History {
                expected,
                revision: 1,
            };
            let pending = query.read(root, goal, &reader).map_err(|_| ())?;
            let released = query
                .release(pending, root, goal, &reader)
                .map_err(|_| ())?;
            match released.finish().map_err(|_| ())? {
                Answer::History(history) => Ok(history),
                Answer::Check(_) => Err(()),
            }
        })
    };
    let record = |request: &EventRequest| {
        holds.writing(WritingAccess::Write, |root, owner| {
            let outcome = ApplicationHistoryWrite {
                root,
                expected,
                goal,
                request,
                recorded_at: 1_700_000_200,
                latest_date: "2023-11-16",
            }
            .append(owner, &holds.shown());
            match outcome {
                Ok(application_history::Append::Saved(_)) => Ok(()),
                _ => Err(()),
            }
        })
    };

    let every = [
        Changes::LongerDatabase,
        Changes::JournalMovedAwayAndBack,
        Changes::VisitEnds,
        Changes::ReviewEnds,
    ];
    // A save reads before it writes, and the write holds its own guard.
    holds.refuse("a draft save", Waits::After(0), &every, || draft(0));
    draft(0).unwrap();
    for waits in holds.write_places(|| draft(1)) {
        holds.refuse("a draft write", waits, &every, || draft(1));
    }

    holds.refuse(
        "a priorities read",
        Waits::After(0),
        &HELD_FILES_AND_VISIT,
        || basis(None),
    );
    let compared = compare().unwrap();
    holds.refuse(
        "a priorities save",
        Waits::After(0),
        &HELD_FILES_AND_VISIT,
        || prioritise(&compared),
    );
    prioritise(&compared).unwrap();
    let next = Change::decode(
        r#"{"kind":"criteria","criteria":[{"text":"Short commute","team":null,"importance":2}]}"#,
    )
    .unwrap();
    let shown = basis(None).unwrap().basis;
    let (following, _) = basis(Some(&shown))
        .unwrap()
        .review(&shown, next, 1_700_000_150)
        .map_err(|_| ())
        .unwrap();
    for waits in holds.write_places(|| prioritise(&following)) {
        holds.refuse("a priorities write", waits, &HELD_FILES_AND_VISIT, || {
            prioritise(&following)
        });
    }

    // The history commands answer on a worker, so their guards are counted here.
    holds.refuse(
        "a history read",
        Waits::After(0),
        &HELD_FILES_AND_VISIT,
        history,
    );
    let shown = route_checks::few_in_each_answer(history).unwrap();
    let applied = EventRequest {
        request: Uuid::new_v4(),
        draft: shown.draft,
        expected_head: shown.head,
        report: None,
        kind: EventKind::Applied,
        date: None,
    };
    holds.refuse(
        "an outcome save",
        Waits::After(0),
        &HELD_FILES_AND_VISIT,
        || record(&applied),
    );
    record(&applied).unwrap();
    let shown = history().unwrap();
    assert_eq!(shown.events.len(), 1);
    let offer = EventRequest {
        request: Uuid::new_v4(),
        draft: shown.draft,
        expected_head: shown.head,
        report: Some(1),
        kind: EventKind::Offer,
        date: None,
    };
    for waits in holds.write_places(|| record(&offer)) {
        holds.refuse("an outcome write", waits, &HELD_FILES_AND_VISIT, || {
            record(&offer)
        });
    }
    record(&offer).unwrap();
    assert_eq!(history().unwrap().events.len(), 2);

    // A draft holds the displayed employer between the two route checks.
    holds.writing(WritingAccess::Read, |root, _| {
        let shown = holds.shown();
        with_verified_employer(
            root,
            &shown,
            &|| Ok(()),
            |_, _| Ok(()),
            |current| {
                assert!(current.current_between_routes());
                holds.visit.set(false);
                assert!(!current.current_between_routes(), "an ended visit");
                holds.visit.set(true);
                assert!(current.current_between_routes());
                let database = fixture.pair.join(DATABASE);
                let original = fs::read(&database).unwrap();
                fs::OpenOptions::new()
                    .append(true)
                    .open(&database)
                    .unwrap()
                    .write_all(b" ")
                    .unwrap();
                assert!(!current.current_between_routes(), "a changed database");
                fs::write(&database, original).unwrap();
                Ok(())
            },
        )
        .unwrap_err();
    });
    println!(
        "\nKAREERO_COMPANY_WRITE_CHECK each_fact_of_a_company_page_guard_refuses_in_its_own_answer"
    );
}
