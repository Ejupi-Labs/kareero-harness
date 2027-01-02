//! SQLite asks a private store before each file operation, and each answer
//! verifies the complete applicant route before and after the store's facts.
//! Count those checks, or change one fact between them and see whether that
//! answer refuses. Only tests build this.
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

/// Which of SQLite's questions a waiting change is for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Waits {
    /// The first one after this many.
    After(usize),
    /// The first one which admits a change of content. The store answers it
    /// with code of its own.
    Admission,
    /// The first one after a written database was closed again.
    Written,
}

/// Nested guards once verified the route about 72 times for each answer.
const MOST_IN_ONE_ANSWER: usize = 4;

type Change = (Between, Box<dyn FnOnce()>);

thread_local! {
    static CHECKS: Cell<usize> = const { Cell::new(0) };
    /// The count at each of the two places which the present answer reached.
    static REACHED: Cell<[Option<usize>; 2]> = const { Cell::new([None; 2]) };
    static CHANGE: RefCell<Option<Change>> = const { RefCell::new(None) };
    /// What SQLite is asking.
    static ASKING: Cell<Option<Question>> = const { Cell::new(None) };
    /// The waiting change is for one of SQLite's own questions.
    static FOR_SQLITE: Cell<Option<Waits>> = const { Cell::new(None) };
    /// How many questions SQLite has asked since the count began.
    static ASKED: Cell<usize> = const { Cell::new(0) };
    /// The present answer ran the waiting change.
    static CHANGED: Cell<bool> = const { Cell::new(false) };
    /// A change of content was admitted since the count began.
    static ADMITTED: Cell<bool> = const { Cell::new(false) };
}

/// One question of SQLite and how often its answer verified the whole route.
#[derive(Clone, Copy, Debug)]
struct Answer {
    question: Question,
    allowed: bool,
    /// The waiting change ran during this answer.
    changed: bool,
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
    if let Some(waits) = FOR_SQLITE.with(Cell::get)
        && !ASKING.with(Cell::get).is_some_and(|question| match waits {
            Waits::After(earlier) => ASKED.with(Cell::get) > earlier,
            Waits::Admission => question == Question::ContentWrites,
            Waits::Written => {
                ADMITTED.with(Cell::get)
                    && question == Question::Originals(PreparedPairUse::AfterClose)
            }
        })
    {
        return;
    }
    let change = CHANGE.with(|slot| {
        let mut slot = slot.borrow_mut();
        slot.as_ref()
            .is_some_and(|(at, _)| *at == point)
            .then(|| slot.take())
            .flatten()
    });
    if let Some((_, change)) = change {
        CHANGED.with(|changed| changed.set(true));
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

/// Make one direct `answer` with `change` applied at `point` of it, and say
/// whether it refused. The answer must reach that point.
pub(crate) fn refuses_a_change(
    point: Between,
    change: impl FnOnce() + 'static,
    answer: impl FnOnce() -> bool,
) -> bool {
    change_at(point, change);
    let allowed = answer();
    assert!(
        CHANGE.with(|slot| slot.borrow_mut().take()).is_none(),
        "the answer never reached {point:?}"
    );
    !allowed
}

/// Run `change` at `point` of the first of SQLite's questions in `run` which
/// gets there, and say whether that same answer allowed the file operation.
pub(crate) fn answer_to_a_change<T>(
    point: Between,
    change: impl FnOnce() + 'static,
    run: impl FnOnce() -> T,
) -> (T, bool) {
    answer_to_a_later_change(0, point, change, run)
}

/// As `answer_to_a_change`, but leave the first `earlier` questions alone.
pub(crate) fn answer_to_a_later_change<T>(
    earlier: usize,
    point: Between,
    change: impl FnOnce() + 'static,
    run: impl FnOnce() -> T,
) -> (T, bool) {
    answer_to_a_change_of(Waits::After(earlier), point, change, run)
}

/// As `answer_to_a_change`, but for the question which `waits` names.
pub(crate) fn answer_to_a_change_of<T>(
    waits: Waits,
    point: Between,
    change: impl FnOnce() + 'static,
    run: impl FnOnce() -> T,
) -> (T, bool) {
    change_at(point, change);
    FOR_SQLITE.with(|only| only.set(Some(waits)));
    let (value, answers) = answers(run);
    FOR_SQLITE.with(|only| only.set(None));
    CHANGE.with(|slot| slot.borrow_mut().take());
    let allowed = answers
        .iter()
        .find(|answer| answer.changed)
        .unwrap_or_else(|| panic!("no question of SQLite reached {point:?}"))
        .allowed;
    (value, allowed)
}

/// How many questions SQLite asks during `run`.
pub(crate) fn questions<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let (value, answers) = answers(run);
    (value, answers.len())
}

/// As `few_in_each_answer`, and say which question of `run`, counted from zero,
/// is the first to admit a change of content. The question before it belongs
/// to the same write, which has not changed anything yet. A run which starts
/// from the same stored state asks its questions in the same order.
pub(crate) fn first_change<T>(run: impl FnOnce() -> T) -> (T, usize) {
    let (value, answers) = answers(run);
    require_few(&answers);
    let first = answers
        .iter()
        .position(|answer| answer.question == Question::ContentWrites)
        .expect("the run admits no change");
    (value, first)
}

/// Which of SQLite's questions during `run`, counted from zero, read a store's
/// own facts between two route checks.
#[cfg(feature = "protected-employer-discovery")]
pub(crate) fn flat_questions<T>(run: impl FnOnce() -> T) -> (T, Vec<usize>) {
    let (value, answers) = answers(run);
    let flat = (0..answers.len())
        .filter(|at| answers[*at].around.is_some())
        .collect();
    (value, flat)
}

/// Require that `run` asks nothing on this thread. A command which answers on
/// its worker cannot be counted here, so its store is counted directly. A
/// command which is refused before it opens a store asks nothing either.
pub(crate) fn none_on_this_thread<T>(run: impl FnOnce() -> T) -> T {
    let (value, answers) = answers(run);
    assert!(
        answers.is_empty(),
        "{} questions were asked on this thread; count them",
        answers.len()
    );
    value
}

/// As `few_in_each_answer`, for a run which can be refused before it reaches a
/// store. Only a refused run may ask nothing.
pub(crate) fn few_in_each_answer_unless_refused<T, E>(
    run: impl FnOnce() -> Result<T, E>,
) -> Result<T, E> {
    let (value, answers) = answers(run);
    if value.is_ok() || !answers.is_empty() {
        require_few(&answers);
    }
    value
}

/// Require between one and a few route checks for every question which SQLite
/// asks during `run`, and exactly one on each side of a store's own facts.
/// `run` must ask at least one question.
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
    assert!(
        !answers.is_empty(),
        "SQLite asked no question on this thread, so nothing was counted"
    );
    for Answer {
        question,
        route_checks,
        around,
        ..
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
    ASKED.with(|asked| asked.set(0));
    ADMITTED.with(|admitted| admitted.set(false));
    let value = asked_questions::follow(
        move |progress| {
            let checks = CHECKS.with(Cell::get);
            match progress {
                Progress::Asked(question) => {
                    ASKING.with(|asking| asking.set(Some(question)));
                    ASKED.with(|asked| asked.set(asked.get() + 1));
                    before.set(checks);
                    REACHED.with(|reached| reached.set([None; 2]));
                    CHANGED.with(|changed| changed.set(false));
                }
                Progress::Answered(question, allowed) => {
                    ASKING.with(|asking| asking.set(None));
                    if question == Question::ContentWrites {
                        ADMITTED.with(|admitted| admitted.set(true));
                    }
                    kept.borrow_mut().push(Answer {
                        question,
                        allowed,
                        changed: CHANGED.with(Cell::get),
                        route_checks: checks - before.get(),
                        around: match REACHED.with(Cell::get) {
                            [Some(first), Some(last)] => {
                                Some([first - before.get(), last - first, checks - last])
                            }
                            _ => None,
                        },
                    });
                }
            }
        },
        run,
    );
    let answers = answers.borrow().clone();
    (value, answers)
}

#[test]
#[should_panic(expected = "asked no question")]
fn a_counted_run_without_a_question_fails() {
    few_in_each_answer(|| ());
}
