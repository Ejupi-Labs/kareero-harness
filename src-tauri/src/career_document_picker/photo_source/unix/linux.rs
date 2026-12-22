use super::{VacancyError, unavailable};
use std::{
    cell::{Cell, RefCell},
    ffi::CString,
    fs::File,
    io::{ErrorKind, Read},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::ffi::OsStrExt,
    },
    path::Path,
};

// Watch the exact child name at every ancestor and the original descriptor.
// Inotify records are bounded, local and retained only through this capture.
pub(super) struct NameContinuity {
    queue: RefCell<File>,
    names: Vec<(i32, Vec<u8>)>,
    original: Cell<Option<i32>>,
    lost: Cell<bool>,
}

const SELF_LOSS: u32 = libc::IN_MOVE_SELF | libc::IN_DELETE_SELF | libc::IN_ATTRIB;
const NAME_CHANGE: u32 =
    libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_ATTRIB;

impl NameContinuity {
    pub(super) fn new(path: &Path) -> Result<Self, VacancyError> {
        let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if fd < 0 {
            return Err(unavailable());
        }
        let mut continuity = Self {
            queue: RefCell::new(unsafe { File::from_raw_fd(fd) }),
            names: Vec::new(),
            original: Cell::new(None),
            lost: Cell::new(false),
        };
        let mut children = path
            .ancestors()
            .filter(|part| part.parent().is_some())
            .collect::<Vec<_>>();
        if children.len() > 128 {
            return Err(unavailable());
        }
        children.reverse();
        for child in children {
            let parent = child.parent().ok_or_else(unavailable)?;
            let name = child
                .file_name()
                .ok_or_else(unavailable)?
                .as_bytes()
                .to_vec();
            let directory =
                CString::new(parent.as_os_str().as_bytes()).map_err(|_| unavailable())?;
            let watch = continuity.add(
                &directory,
                SELF_LOSS | NAME_CHANGE | libc::IN_ONLYDIR | libc::IN_DONT_FOLLOW,
            )?;
            continuity.names.push((watch, name));
        }
        continuity
            .current()
            .then_some(continuity)
            .ok_or_else(unavailable)
    }

    fn add(&self, path: &CString, mask: u32) -> Result<i32, VacancyError> {
        let watch = unsafe {
            libc::inotify_add_watch(
                self.queue.borrow().as_raw_fd(),
                path.as_ptr(),
                mask | libc::IN_MASK_ADD,
            )
        };
        if watch < 0 {
            Err(unavailable())
        } else {
            Ok(watch)
        }
    }

    pub(super) fn watch_original(&self, file: &File) -> Result<(), VacancyError> {
        let descriptor = CString::new(format!("/proc/self/fd/{}", file.as_raw_fd()))
            .map_err(|_| unavailable())?;
        self.original.set(Some(self.add(
            &descriptor,
            SELF_LOSS | libc::IN_MODIFY | libc::IN_CLOSE_WRITE,
        )?));
        self.current().then_some(()).ok_or_else(unavailable)
    }

    pub(super) fn current(&self) -> bool {
        if self.lost.get() {
            return false;
        }
        if !self.drain() {
            self.lost.set(true);
            return false;
        }
        true
    }

    fn drain(&self) -> bool {
        let mut queue = self.queue.borrow_mut();
        let mut buffer = [0u8; 8192];
        // A continuously flooded or overflowing queue cannot prove current
        // custody. Bound observation work as well as file and decoder work.
        for _ in 0..64 {
            let count = match queue.read(&mut buffer) {
                Ok(0) => return false,
                Ok(count) => count,
                Err(error) if error.kind() == ErrorKind::WouldBlock => return true,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return false,
            };
            let mut records = &buffer[..count];
            while !records.is_empty() {
                let header_size = std::mem::size_of::<libc::inotify_event>();
                let Some(header) = records.get(..header_size) else {
                    return false;
                };
                let event = unsafe {
                    std::ptr::read_unaligned(header.as_ptr().cast::<libc::inotify_event>())
                };
                let Some(size) = header_size.checked_add(event.len as usize) else {
                    return false;
                };
                let Some(padded) = records.get(header_size..size) else {
                    return false;
                };
                let name = padded.split(|byte| *byte == 0).next().unwrap_or_default();
                if event.mask & (libc::IN_Q_OVERFLOW | libc::IN_IGNORED | libc::IN_UNMOUNT) != 0
                    || self.original.get() == Some(event.wd)
                    || (name.is_empty() && event.mask & SELF_LOSS != 0)
                    || self
                        .names
                        .iter()
                        .any(|(watch, selected)| *watch == event.wd && selected.as_slice() == name)
                {
                    return false;
                }
                records = &records[size..];
            }
        }
        false
    }
}
