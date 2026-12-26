//! Synchronous, thread-local observations for the isolated bound reservation actor.
use super::AdmissionReservation;
use std::cell::Cell;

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
