//! Let a test of the application follow each question which SQLite asks the
//! owner of a prepared pair. An ordinary build does not contain this module.
use super::PreparedPairUse;
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Question {
    Originals(PreparedPairUse),
    ContentWrites,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Progress {
    Asked(Question),
    Answered(Question),
}

type Follower = Box<dyn FnMut(Progress)>;

thread_local! {
    static FOLLOWER: RefCell<Option<Follower>> = const { RefCell::new(None) };
}

struct Following;

impl Drop for Following {
    fn drop(&mut self) {
        FOLLOWER.with(|slot| slot.replace(None));
    }
}

/// Follow every question which this thread asks during `run`.
pub fn follow<T>(follower: impl FnMut(Progress) + 'static, run: impl FnOnce() -> T) -> T {
    FOLLOWER.with(|slot| {
        let previous = slot.replace(Some(Box::new(follower)));
        assert!(previous.is_none(), "the questions are already followed");
    });
    let _following = Following;
    run()
}

pub(super) struct Open(Question);

impl Open {
    pub(super) fn new(question: Question) -> Self {
        report(Progress::Asked(question));
        Self(question)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        report(Progress::Answered(self.0));
    }
}

fn report(progress: Progress) {
    FOLLOWER.with(|slot| {
        if let Some(follower) = slot.borrow_mut().as_mut() {
            follower(progress);
        }
    });
}
