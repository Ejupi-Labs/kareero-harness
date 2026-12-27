//! Pause one verified write for a single company in the native dispatch test.
use super::Uuid;
use std::{collections::BTreeMap, sync::Mutex};

type Pause = Box<dyn FnOnce() + Send>;
static PAUSES: Mutex<BTreeMap<Uuid, Option<Pause>>> = Mutex::new(BTreeMap::new());

struct Reservation(Uuid);

impl Drop for Reservation {
    fn drop(&mut self) {
        PAUSES.lock().unwrap().remove(&self.0);
    }
}

pub(crate) fn with_write_pause<T>(
    company: Uuid,
    pause: impl FnOnce() + Send + 'static,
    run: impl FnOnce() -> T,
) -> T {
    {
        let mut pauses = PAUSES.lock().unwrap();
        if let std::collections::btree_map::Entry::Vacant(slot) = pauses.entry(company) {
            slot.insert(Some(Box::new(pause)));
        } else {
            drop(pauses);
            panic!("a pause is already reserved for this company");
        }
    }
    let _reservation = Reservation(company);
    run()
}

pub(super) fn before_commit(company: Uuid) {
    // Keep the reservation until the test scope ends, but consume the pause
    // once and never wait for the test while holding the registry lock.
    let pause = PAUSES.lock().unwrap().get_mut(&company).map(Option::take);
    match pause {
        Some(Some(wait)) => wait(),
        Some(None) => panic!("the same note reached the write step twice"),
        None => (),
    }
}
