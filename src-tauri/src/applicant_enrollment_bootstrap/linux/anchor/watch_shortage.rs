//! Stand in for the system's limit of file watches. The test program answers
//! `inotify_init1` itself, so a test can refuse a watch to this thread, also
//! to SQLite's own store, without taking any from other programs. Only tests
//! build this.
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

#[derive(Clone, Copy)]
enum Limit {
    None,
    /// This many more may open.
    Opens(usize),
    /// No more than this many of this thread's watches may be open at once.
    Held(usize),
}

thread_local! {
    static LIMIT: Cell<Limit> = const { Cell::new(Limit::None) };
    static ASKED: Cell<usize> = const { Cell::new(0) };
    /// Every queue given to this thread, with what its descriptor named.
    static GIVEN: RefCell<Vec<(i32, PathBuf)>> = const { RefCell::new(Vec::new()) };
}

type Init = unsafe extern "C" fn(libc::c_int) -> libc::c_int;

#[unsafe(no_mangle)]
pub extern "C" fn inotify_init1(flags: libc::c_int) -> libc::c_int {
    ASKED.set(ASKED.get() + 1);
    let allowed = match LIMIT.get() {
        Limit::None => true,
        Limit::Opens(left) => {
            LIMIT.set(Limit::Opens(left.saturating_sub(1)));
            left > 0
        }
        Limit::Held(most) => held() < most,
    };
    if !allowed {
        unsafe { *libc::__errno_location() = libc::EMFILE };
        return -1;
    }
    let next = unsafe { libc::dlsym(libc::RTLD_NEXT, c"inotify_init1".as_ptr()) };
    assert!(!next.is_null(), "the system offers no inotify");
    let next = unsafe { std::mem::transmute::<*mut libc::c_void, Init>(next) };
    let queue = unsafe { next(flags) };
    if queue >= 0 {
        GIVEN.with_borrow_mut(|given| {
            given.retain(|(held, _)| *held != queue);
            given.push((queue, named(queue)));
        });
    }
    queue
}

fn named(queue: i32) -> PathBuf {
    std::fs::read_link(format!("/proc/self/fd/{queue}")).unwrap_or_default()
}

/// How many of this thread's queues are still open.
pub(crate) fn held() -> usize {
    GIVEN.with_borrow_mut(|given| {
        given.retain(|(queue, name)| named(*queue) == *name);
        given.len()
    })
}

/// How many queues this thread has asked for.
pub(crate) fn asked() -> usize {
    ASKED.get()
}

/// Allow `opens` more queues on this thread and refuse every further one.
pub(crate) fn refuse_after(opens: usize) {
    LIMIT.set(Limit::Opens(opens));
}

/// Leave room for no more than `most` queues of this thread at once.
pub(crate) fn hold_at_most(most: usize) {
    LIMIT.set(Limit::Held(most));
}

/// Take the limit away again.
pub(crate) fn lift() {
    LIMIT.set(Limit::None);
}
