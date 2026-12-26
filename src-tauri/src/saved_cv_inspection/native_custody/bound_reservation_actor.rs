//! Synchronous, thread-local observations for the isolated bound reservation actor.
use super::AdmissionReservation;
use crate::saved_cv_inspection::contract::PassageCommitment;
use std::cell::Cell;
use std::cell::RefCell;

pub(crate) type Observer = fn(&str, Option<&AdmissionReservation>);

thread_local! {
    static OBSERVER: Cell<Option<Observer>> = const { Cell::new(None) };
}

pub(crate) fn observing<T>(observer: Observer, operation: impl FnOnce() -> T) -> T {
    struct Reset;

    impl Drop for Reset {
        fn drop(&mut self) {
            OBSERVER.set(None);
        }
    }

    assert!(OBSERVER.get().is_none());
    OBSERVER.set(Some(observer));
    let _reset = Reset;
    operation()
}

pub(crate) fn observe(point: &str, reservation: Option<&AdmissionReservation>) {
    if let Some(observer) = OBSERVER.get() {
        observer(point, reservation);
    }
}

type StaleObserver = fn(&AdmissionReservation, &PassageCommitment);

struct StaleComparison {
    earlier: PassageCommitment,
    observe: StaleObserver,
    current: Option<PassageCommitment>,
    compared: bool,
    rechecked: bool,
    released: bool,
}

thread_local! {
    static STALE: RefCell<Option<StaleComparison>> = const { RefCell::new(None) };
}

pub(crate) fn observing_stale<T>(
    earlier: PassageCommitment,
    observe: StaleObserver,
    operation: impl FnOnce() -> T,
) -> T {
    struct Reset;

    impl Drop for Reset {
        fn drop(&mut self) {
            STALE.take();
        }
    }

    assert!(
        STALE
            .replace(Some(StaleComparison {
                earlier,
                observe,
                current: None,
                compared: false,
                rechecked: false,
                released: false,
            }))
            .is_none()
    );
    let _reset = Reset;
    let result = operation();
    assert!(STALE.with_borrow(|slot| {
        let comparison = slot.as_ref().unwrap();
        comparison.compared && comparison.rechecked && comparison.released
    }));
    result
}

pub(crate) fn proposal_commitment(current: &PassageCommitment) -> PassageCommitment {
    STALE.with_borrow_mut(|slot| {
        if let Some(comparison) = slot {
            assert_ne!(comparison.earlier, *current);
            assert!(comparison.current.replace(current.clone()).is_none());
            comparison.earlier.clone()
        } else {
            current.clone()
        }
    })
}

pub(crate) fn compared_stale(proposal: &AdmissionReservation, current: &PassageCommitment) {
    let observer = STALE.with_borrow_mut(|slot| {
        slot.as_mut().map(|comparison| {
            assert!(!comparison.compared);
            assert_eq!(
                proposal.passage_commitment.as_ref(),
                Some(&comparison.earlier)
            );
            assert_eq!(comparison.current.as_ref(), Some(current));
            assert_ne!(&comparison.earlier, current);
            comparison.compared = true;
            comparison.observe
        })
    });
    if let Some(observer) = observer {
        observer(proposal, current);
    }
}

pub(crate) fn rechecked_stale() {
    STALE.with_borrow_mut(|slot| {
        if let Some(comparison) = slot {
            assert!(comparison.compared && !comparison.rechecked);
            comparison.rechecked = true;
        }
    });
}

pub(crate) fn released_stale() -> bool {
    STALE.with_borrow_mut(|slot| {
        let Some(comparison) = slot else { return false };
        if !comparison.rechecked {
            return false;
        }
        assert!(!comparison.released);
        comparison.released = true;
        true
    })
}
