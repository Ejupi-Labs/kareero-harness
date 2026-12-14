//! Preserve the provider namespace witness while a computed passive reply changes threads.
use super::{AccessError, DIRECTORY, HeldBudget, LEDGER, UNAVAILABLE, checked, child};
use rustix::{
    fd::{AsRawFd, OwnedFd},
    fs::{
        AtFlags, CWD, FileType, fstat,
        inotify::{self, CreateFlags, Reader, WatchFlags},
        statat,
    },
    io::Errno,
};
use std::{cell::Cell, mem::MaybeUninit, path::Path};

enum Original {
    Present(HeldBudget),
    // Keep the original root alive even when there was no provider directory at entry.
    Absent { _root: OwnedFd },
}

pub(crate) struct ShelfWatch {
    original: Original,
    events: OwnedFd,
    profile_watch: i32,
    directory_watch: Option<i32>,
    disputed: Cell<bool>,
}

impl ShelfWatch {
    pub(crate) fn new(profile: &Path) -> Result<Self, AccessError> {
        let root = HeldBudget::open_profile(profile)?;
        let events =
            inotify::init(CreateFlags::NONBLOCK | CreateFlags::CLOEXEC).map_err(|_| UNAVAILABLE)?;
        let flags = WatchFlags::ATTRIB
            | WatchFlags::MOVE_SELF
            | WatchFlags::DELETE_SELF
            | WatchFlags::MOVED_FROM
            | WatchFlags::MOVED_TO
            | WatchFlags::CREATE
            | WatchFlags::DELETE;
        let watch = |fd: &OwnedFd| {
            inotify::add_watch(&events, format!("/proc/self/fd/{}", fd.as_raw_fd()), flags)
                .map_err(|_| UNAVAILABLE)
        };
        let profile_watch = watch(&root)?;
        if checked(
            fstat(&root).map_err(|_| UNAVAILABLE)?,
            FileType::Directory,
            false,
        )? != checked(
            statat(CWD, profile, AtFlags::SYMLINK_NOFOLLOW).map_err(|_| UNAVAILABLE)?,
            FileType::Directory,
            false,
        )? {
            return Err(UNAVAILABLE);
        }
        let (original, directory_watch) = if child(&root, DIRECTORY)?.is_some() {
            let held = HeldBudget::from_profile(profile, root)?;
            let directory_watch = watch(&held.directory)?;
            if directory_watch == profile_watch {
                return Err(UNAVAILABLE);
            }
            held.check_path()?;
            (Original::Present(held), Some(directory_watch))
        } else {
            (Original::Absent { _root: root }, None)
        };
        let observed = Self {
            original,
            events,
            profile_watch,
            directory_watch,
            disputed: Cell::new(false),
        };
        if !observed.unchanged() {
            return Err(UNAVAILABLE);
        }
        Ok(observed)
    }

    pub(crate) fn held(&self) -> Option<&HeldBudget> {
        match &self.original {
            Original::Present(held) => Some(held),
            Original::Absent { .. } => None,
        }
    }

    pub(crate) fn unchanged(&self) -> bool {
        if self.disputed.get() {
            return false;
        }
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut reader = Reader::new(&self.events, &mut buffer);
        // Unrelated app-local work may generate events. Bound the work to clear a queue.
        for _ in 0..1024 {
            match reader.next() {
                Err(Errno::AGAIN) => return true,
                Err(Errno::INTR) => continue,
                Err(_) => break,
                Ok(event) => {
                    // A watch disappearing, an unmount, overflow or a change to the watched
                    // directory itself has no child name. None can establish continuity.
                    let Some(name) = event.file_name() else { break };
                    if event.wd() == self.profile_watch {
                        if name == DIRECTORY {
                            break;
                        }
                    } else if Some(event.wd()) == self.directory_watch {
                        if name == LEDGER
                            || matches!(
                                name.to_bytes(),
                                b"request-budget.sqlite3-journal"
                                    | b"request-budget.sqlite3-wal"
                                    | b"request-budget.sqlite3-shm"
                            )
                        {
                            break;
                        }
                    } else {
                        break;
                    }
                }
            }
        }
        self.disputed.set(true);
        false
    }
}
