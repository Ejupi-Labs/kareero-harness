//! Keep observed movement sticky throughout one native proposal, including a
//! move back to the original name between two commands. Failure to observe
//! continuity with the live kernel queue makes this proposal unusable.
use super::*;
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};

thread_local! {
    /// The system refused a file watch on this thread.
    static REFUSED: Cell<bool> = const { Cell::new(false) };
}

/// Linux allows each person only a few file watches, shared by all programs.
/// Keep a refusal for the words of a later answer. It changes no decision.
fn note_shortage(codes: &[i32]) {
    if io::Error::last_os_error()
        .raw_os_error()
        .is_some_and(|code| codes.contains(&code))
    {
        REFUSED.set(true);
    }
}

/// Start to listen for a refused file watch during one command.
pub(crate) fn forget_watch_shortage() {
    REFUSED.set(false);
    private_sqlite::forget_refused_watch();
}

/// Whether a file watch was refused since, or one is refused now.
pub(crate) fn short_of_watches() -> bool {
    EventQueue::open().is_err() || REFUSED.get() || private_sqlite::was_refused_a_watch()
}

pub(super) struct EventQueue(File);

impl EventQueue {
    pub(super) fn open() -> Result<Self, Unconfirmed> {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            note_shortage(&[libc::EMFILE, libc::ENFILE, libc::ENOMEM]);
            return Err(Unconfirmed);
        }
        Ok(Self(unsafe { File::from_raw_fd(fd) }))
    }
    pub(super) fn watch(&self, original: &File, mask: u32) -> Result<i32, Unconfirmed> {
        let path = CString::new(descriptor_path(original)).map_err(|_| Unconfirmed)?;
        let watch = unsafe {
            libc::inotify_add_watch(self.0.as_raw_fd(), path.as_ptr(), mask | libc::IN_MASK_ADD)
        };
        if watch < 0 {
            note_shortage(&[libc::ENOSPC, libc::ENOMEM]);
            Err(Unconfirmed)
        } else {
            Ok(watch)
        }
    }
    pub(super) fn drain(
        &mut self,
        mut inspect: impl FnMut(u32, &[u8]) -> Result<(), Unconfirmed>,
    ) -> Result<(), Unconfirmed> {
        self.drain_native(|_, mask, _, name| inspect(mask, name))
    }
    /// The one actual workspace publication needs the native watch identity and
    /// paired rename cookie. Ordinary continuity retains its existing callback.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn drain_native(
        &mut self,
        mut inspect: impl FnMut(i32, u32, u32, &[u8]) -> Result<(), Unconfirmed>,
    ) -> Result<(), Unconfirmed> {
        let mut buffer = [0u8; 8192];
        loop {
            let count = match self.0.read(&mut buffer) {
                Ok(0) => return Err(Unconfirmed),
                Ok(count) => count,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(Unconfirmed),
            };
            let mut events = &buffer[..count];
            while !events.is_empty() {
                let size = std::mem::size_of::<libc::inotify_event>();
                let header = events.get(..size).ok_or(Unconfirmed)?;
                let event = unsafe {
                    std::ptr::read_unaligned(header.as_ptr().cast::<libc::inotify_event>())
                };
                let length = size.checked_add(event.len as usize).ok_or(Unconfirmed)?;
                let padded = events.get(size..length).ok_or(Unconfirmed)?;
                let name = padded.split(|byte| *byte == 0).next().unwrap_or_default();
                if event.mask & (libc::IN_Q_OVERFLOW | libc::IN_IGNORED | libc::IN_UNMOUNT) != 0 {
                    return Err(Unconfirmed);
                }
                inspect(event.wd, event.mask, event.cookie, name)?;
                events = &events[length..];
            }
        }
    }
}

#[derive(Clone)]
pub(crate) struct OriginalContinuity(Arc<Mutex<Option<EventQueue>>>);
impl OriginalContinuity {
    pub(crate) fn new() -> Result<Self, Unconfirmed> {
        Ok(Self(Arc::new(Mutex::new(Some(EventQueue::open()?)))))
    }
    pub(crate) fn observe(&self, original: &File, immutable: bool) -> Result<(), Unconfirmed> {
        let events = if immutable {
            libc::IN_MODIFY | libc::IN_CLOSE_WRITE
        } else {
            0
        };
        self.observe_changes(original, events)
    }
    /// Watch an existing database whose ordinary readers may open writable
    /// descriptors for journal recovery. A close alone does not change contents.
    pub(crate) fn observe_database(&self, main: &File) -> Result<(), Unconfirmed> {
        self.observe_changes(main, libc::IN_MODIFY)
    }

    pub(super) fn observe_changes(&self, original: &File, events: u32) -> Result<(), Unconfirmed> {
        let mut state = self.0.lock().map_err(|_| Unconfirmed)?;
        let queue = state.as_ref().ok_or(Unconfirmed)?;
        let mask = libc::IN_MOVE_SELF | libc::IN_DELETE_SELF | libc::IN_ATTRIB | events;
        if queue.watch(original, mask).is_err() {
            *state = None;
            return Err(Unconfirmed);
        }
        Ok(())
    }
    #[cfg(test)]
    pub(super) fn remove_original_watch(&self, original: &File) -> Result<(), Unconfirmed> {
        let state = self.0.lock().map_err(|_| Unconfirmed)?;
        let queue = state.as_ref().ok_or(Unconfirmed)?;
        let watch = queue.watch(original, libc::IN_ATTRIB)?;
        if unsafe { libc::inotify_rm_watch(queue.0.as_raw_fd(), watch) } == 0 {
            Ok(())
        } else {
            Err(Unconfirmed)
        }
    }
    pub(crate) fn current(&self) -> bool {
        let Ok(mut state) = self.0.lock() else {
            return false;
        };
        let Some(queue) = state.as_mut() else {
            return false;
        };
        // A directory also reports metadata events about its *children*.
        // Changes to watched originals themselves have an empty entry name.
        if queue
            .drain(|_, name| {
                if name.is_empty() {
                    Err(Unconfirmed)
                } else {
                    Ok(())
                }
            })
            .is_err()
        {
            *state = None;
            return false;
        }
        true
    }
}

/// Preserve the absence of exact names during a passive read and its reply.
/// The independently opened parent descriptor carries no account or registry lock.
#[derive(Clone)]
pub(super) struct AbsentReadNames(Arc<Mutex<AbsentReadNamesState>>);

struct AbsentReadNamesState {
    parent: File,
    names: &'static [&'static CStr],
    events: Option<EventQueue>,
}

impl AbsentReadNames {
    pub(super) fn observe(
        parent: &File,
        names: &'static [&'static CStr],
    ) -> Result<Self, Unconfirmed> {
        let parent = File::open(descriptor_path(parent))?;
        let events = EventQueue::open()?;
        events.watch(
            &parent,
            libc::IN_CREATE
                | libc::IN_DELETE
                | libc::IN_MOVED_FROM
                | libc::IN_MOVED_TO
                | libc::IN_MOVE_SELF
                | libc::IN_DELETE_SELF
                | libc::IN_ATTRIB,
        )?;
        let observed = Self(Arc::new(Mutex::new(AbsentReadNamesState {
            parent,
            names,
            events: Some(events),
        })));
        observed.current().then_some(observed).ok_or(Unconfirmed)
    }

    pub(super) fn current(&self) -> bool {
        self.0.lock().is_ok_and(|mut state| state.current())
    }
}

impl AbsentReadNamesState {
    fn current(&mut self) -> bool {
        let Some(events) = self.events.as_mut() else {
            return false;
        };
        let names = self.names;
        let unchanged = |queue: &mut EventQueue| {
            queue.drain(|_, name| {
                if name.is_empty() || names.iter().any(|required| required.to_bytes() == name) {
                    return Err(Unconfirmed);
                }
                Ok(())
            })
        };
        let current = unchanged(events).is_ok()
            && names
                .iter()
                .all(|name| observed_leaf(&self.parent, name).is_ok_and(|found| found.is_none()))
            && unchanged(events).is_ok();
        if !current {
            self.events = None;
        }
        current
    }
}

/// Observe unexpected content writes separately from the permanent original
/// route and object watches. Only the pinned pager may open a write interval.
pub(crate) struct PreparedRegistryContent(RefCell<PreparedRegistryContentState>);

enum PreparedRegistryContentState {
    Watching(OriginalContinuity),
    /// Holds the queue which watches again after the write, so that a
    /// shortage of queues is met while nothing has changed yet.
    PagerWriting(OriginalContinuity),
    Disputed,
}

impl PreparedRegistryContent {
    pub(crate) fn new() -> Result<Self, Unconfirmed> {
        Ok(Self(RefCell::new(PreparedRegistryContentState::Watching(
            OriginalContinuity::new()?,
        ))))
    }

    pub(crate) fn watch(&self, leaf: &File) -> Result<(), Unconfirmed> {
        match &*self.0.borrow() {
            PreparedRegistryContentState::Watching(queue) => {
                queue.observe_changes(leaf, libc::IN_MODIFY)
            }
            _ => Err(Unconfirmed),
        }
    }

    pub(crate) fn current(&self) -> bool {
        match &*self.0.borrow() {
            PreparedRegistryContentState::Watching(queue) => queue.current(),
            PreparedRegistryContentState::PagerWriting(_) => true,
            PreparedRegistryContentState::Disputed => false,
        }
    }

    pub(super) fn begin_pager_write(&self) -> bool {
        let prior = self.0.replace(PreparedRegistryContentState::Disputed);
        if !matches!(&prior, PreparedRegistryContentState::Watching(queue) if queue.current()) {
            return false;
        }
        // Give up the old queue first, so that one write needs no more.
        drop(prior);
        let Ok(next) = OriginalContinuity::new() else {
            return false;
        };
        self.0
            .replace(PreparedRegistryContentState::PagerWriting(next));
        true
    }

    pub(super) fn finish_pager_write(&self, main: &File, journal: &File) -> bool {
        let mut state = self.0.borrow_mut();
        if let PreparedRegistryContentState::Watching(queue) = &*state {
            return queue.current();
        }
        let PreparedRegistryContentState::PagerWriting(next) =
            std::mem::replace(&mut *state, PreparedRegistryContentState::Disputed)
        else {
            return false;
        };
        if [main, journal]
            .into_iter()
            .any(|leaf| next.observe_changes(leaf, libc::IN_MODIFY).is_err())
        {
            return false;
        }
        *state = PreparedRegistryContentState::Watching(next);
        true
    }
}

/// Deny-only continuity for exact child names, including a briefly created
/// and removed namespace or unsupported SQLite sidecar while a reply waits.
#[derive(Clone)]
pub(in super::super) struct NamespaceContinuity {
    names: Vec<CString>,
    all_names: bool,
    ignored: Option<CString>,
    queue: Arc<Mutex<Option<EventQueue>>>,
}

impl NamespaceContinuity {
    pub(in super::super) fn observe(parent: &File, names: &[&CStr]) -> Result<Self, Unconfirmed> {
        Self::observe_names(parent, names, false)
    }

    pub(in super::super) fn observe_all(parent: &File) -> Result<Self, Unconfirmed> {
        Self::observe_names(parent, &[], true)
    }

    pub(super) fn observe_except(parent: &File, ignored: &CStr) -> Result<Self, Unconfirmed> {
        let mut continuity = Self::observe_all(parent)?;
        continuity.ignored = Some(ignored.to_owned());
        Ok(continuity)
    }

    fn observe_names(parent: &File, names: &[&CStr], all_names: bool) -> Result<Self, Unconfirmed> {
        let queue = EventQueue::open()?;
        queue.watch(
            parent,
            libc::IN_CREATE
                | libc::IN_DELETE
                | libc::IN_MOVED_FROM
                | libc::IN_MOVED_TO
                | libc::IN_MOVE_SELF
                | libc::IN_DELETE_SELF,
        )?;
        Ok(Self {
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            all_names,
            ignored: None,
            queue: Arc::new(Mutex::new(Some(queue))),
        })
    }

    pub(in super::super) fn current(&self) -> bool {
        let Ok(mut state) = self.queue.lock() else {
            return false;
        };
        let Some(queue) = state.as_mut() else {
            return false;
        };
        if queue
            .drain(|_, name| {
                if name.is_empty()
                    || (self
                        .ignored
                        .as_ref()
                        .is_none_or(|ignored| ignored.to_bytes() != name)
                        && (self.all_names
                            || self
                                .names
                                .iter()
                                .any(|expected| expected.to_bytes() == name)))
                {
                    Err(Unconfirmed)
                } else {
                    Ok(())
                }
            })
            .is_err()
        {
            *state = None;
            return false;
        }
        true
    }
}

// Bind a new object to its exact creation and require no intervening name
// transition while joining its descriptor.
pub(in super::super) struct ExpectedDirectoryCreation {
    queue: EventQueue,
    name: CString,
    expected: u32,
    created: bool,
    disputed: bool,
}
impl ExpectedDirectoryCreation {
    pub(in super::super) fn observe(parent: &File, name: &CStr) -> Result<Self, Unconfirmed> {
        Self::observe_creation(parent, name, libc::IN_CREATE | libc::IN_ISDIR)
    }

    pub(super) fn observe_file(parent: &File, name: &CStr) -> Result<Self, Unconfirmed> {
        Self::observe_creation(parent, name, libc::IN_CREATE)
    }

    fn observe_creation(parent: &File, name: &CStr, expected: u32) -> Result<Self, Unconfirmed> {
        let queue = EventQueue::open()?;
        queue.watch(
            parent,
            libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO,
        )?;
        Ok(Self {
            queue,
            name: name.to_owned(),
            expected,
            created: false,
            disputed: false,
        })
    }
    pub(in super::super) fn confirm(&mut self) -> Result<(), Unconfirmed> {
        if self.disputed {
            return Err(Unconfirmed);
        }
        let mut created = self.created;
        let observed = self.queue.drain(|mask, name| {
            if self.name.to_bytes() == name {
                if created || mask != self.expected {
                    return Err(Unconfirmed);
                }
                created = true;
            }
            Ok(())
        });
        self.disputed = observed.is_err() || !created;
        self.created = created;
        if self.disputed {
            Err(Unconfirmed)
        } else {
            Ok(())
        }
    }
}
