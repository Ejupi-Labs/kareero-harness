//! SQLite asks a private store before each file operation, and each answer
//! verifies the complete applicant route before and after the store's facts.
//! Count those checks, or change an original between them. Only tests build this.
use private_sqlite::{
    PreparedPairUse,
    asked_questions::{self, Progress, Question},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// The two places in one answer where an original can change unseen by the
/// check before it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Between {
    RouteAndOwnFacts,
    OwnFactsAndRoute,
}

/// Nested guards once verified the route about 72 times for each answer.
const MOST_IN_ONE_ANSWER: usize = 4;

type Change = (Between, Box<dyn FnOnce()>);

thread_local! {
    static CHECKS: Cell<usize> = const { Cell::new(0) };
    /// The count at each of the two places which the present answer reached.
    static REACHED: Cell<[Option<usize>; 2]> = const { Cell::new([None; 2]) };
    static CHANGE: RefCell<Option<Change>> = const { RefCell::new(None) };
}

/// One question of SQLite and how often its answer verified the whole route.
#[derive(Clone, Copy, Debug)]
struct Answer {
    question: Question,
    route_checks: usize,
    /// Checks before, among and after the own facts of a flat answer.
    around: Option<[usize; 3]>,
}

pub(super) fn count() {
    CHECKS.with(|checks| checks.set(checks.get() + 1));
}

pub(super) fn reach(point: Between) {
    REACHED.with(|reached| {
        let mut places = reached.get();
        places[usize::from(point == Between::OwnFactsAndRoute)] = Some(CHECKS.with(Cell::get));
        reached.set(places);
    });
    let change = CHANGE.with(|slot| {
        let mut slot = slot.borrow_mut();
        slot.as_ref()
            .is_some_and(|(at, _)| *at == point)
            .then(|| slot.take())
            .flatten()
    });
    if let Some((_, change)) = change {
        change();
    }
}

/// Run `change` once, at `point` of the next answer.
pub(crate) fn change_at(point: Between, change: impl FnOnce() + 'static) {
    CHANGE.with(|slot| {
        let previous = slot.replace(Some((point, Box::new(change))));
        assert!(previous.is_none(), "a change is already waiting");
    });
}

/// Require between one and a few route checks for every question which SQLite
/// asks during `run`, and exactly one on each side of a store's own facts.
pub(crate) fn few_in_each_answer<T>(run: impl FnOnce() -> T) -> T {
    let (value, answers) = answers(run);
    require_few(&answers);
    value
}

/// Require the same of a first save, and every kind of question from SQLite.
pub(crate) fn few_in_each_answer_of_a_first_save<T>(save: impl FnOnce() -> T) -> T {
    let (value, answers) = answers(save);
    require_few(&answers);
    for question in [
        Question::Originals(PreparedPairUse::OriginalObjects),
        Question::Originals(PreparedPairUse::BeforeHeaderInvalidation),
        Question::Originals(PreparedPairUse::AfterHeaderSync),
        Question::Originals(PreparedPairUse::BeforeClose),
        Question::Originals(PreparedPairUse::AfterClose),
        Question::ContentWrites,
    ] {
        assert!(
            answers.iter().any(|answer| answer.question == question),
            "a first save never asked {question:?}"
        );
    }
    value
}

fn require_few(answers: &[Answer]) {
    for Answer {
        question,
        route_checks,
        around,
    } in answers
    {
        assert!(
            (1..=MOST_IN_ONE_ANSWER).contains(route_checks),
            "the answer to {question:?} verified the complete route {route_checks} times"
        );
        assert!(
            around.is_none_or(|checks| checks == [1, 0, 1]),
            "the answer to {question:?} verified the route {around:?} times around its own facts"
        );
    }
}

/// Every question which SQLite asks during `run`, in order.
fn answers<T>(run: impl FnOnce() -> T) -> (T, Vec<Answer>) {
    let answers = Rc::new(RefCell::new(Vec::new()));
    let kept = Rc::clone(&answers);
    let before = Cell::new(0);
    let value = asked_questions::follow(
        move |progress| {
            let checks = CHECKS.with(Cell::get);
            match progress {
                Progress::Asked(_) => {
                    before.set(checks);
                    REACHED.with(|reached| reached.set([None; 2]));
                }
                Progress::Answered(question) => kept.borrow_mut().push(Answer {
                    question,
                    route_checks: checks - before.get(),
                    around: match REACHED.with(Cell::get) {
                        [Some(first), Some(last)] => {
                            Some([first - before.get(), last - first, checks - last])
                        }
                        _ => None,
                    },
                }),
            }
        },
        run,
    );
    let answers = answers.borrow().clone();
    (value, answers)
}
