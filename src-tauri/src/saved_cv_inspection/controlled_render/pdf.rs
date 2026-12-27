//! Hold the Writer's output inode through the entire native decode.
use super::{Failure, Limits, file_identity, process};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    fs::File,
    io,
    marker::PhantomData,
    os::{
        fd::{AsRawFd, RawFd},
        unix::fs::{FileExt, MetadataExt},
    },
    path::PathBuf,
    rc::Rc,
};

pub(super) const WORKER_PDF: &str = "/input.pdf";

// Linux fcntl's thread-owner ABI. The lease signal stays on this synchronous caller.
const F_SETOWN_EX: libc::c_int = 15;
const F_OWNER_TID: libc::c_int = 0;

#[repr(C)]
struct LeaseOwner {
    kind: libc::c_int,
    tid: libc::pid_t,
}

struct LeaseSignal {
    signals: libc::sigset_t,
    previous: libc::sigset_t,
    same_thread: PhantomData<Rc<()>>,
}

impl LeaseSignal {
    fn block() -> io::Result<Self> {
        unsafe {
            let mut signals = std::mem::zeroed();
            let mut previous = std::mem::zeroed();
            libc::sigemptyset(&mut signals);
            libc::sigaddset(&mut signals, libc::SIGIO);
            let result = libc::pthread_sigmask(libc::SIG_BLOCK, &signals, &mut previous);
            if result != 0 {
                return Err(io::Error::from_raw_os_error(result));
            }
            Ok(Self {
                signals,
                previous,
                same_thread: PhantomData,
            })
        }
    }

    fn pending() -> io::Result<bool> {
        unsafe {
            let mut signals = std::mem::zeroed();
            if libc::sigpending(&mut signals) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(libc::sigismember(&signals, libc::SIGIO) == 1)
        }
    }

    fn discard_lease_notification(&self) {
        let immediate = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        unsafe {
            libc::sigtimedwait(&self.signals, std::ptr::null_mut(), &immediate);
        }
    }
}

impl Drop for LeaseSignal {
    fn drop(&mut self) {
        unsafe {
            libc::pthread_sigmask(libc::SIG_SETMASK, &self.previous, std::ptr::null_mut());
        }
    }
}

pub(super) struct Pdf {
    path: RefCell<PathBuf>,
    held: File,
    identity: (u64, u64),
    sha256: String,
    signal: LeaseSignal,
}

impl Pdf {
    pub(super) fn acquire(path: PathBuf) -> Result<Self, Failure> {
        let held = process::open_bounded(&path, Limits::PDF)?;
        let metadata = held.metadata()?;
        let identity = (metadata.dev(), metadata.ino());
        let signal = LeaseSignal::block()?;
        if LeaseSignal::pending()? {
            return Err(Failure::evidence());
        }
        let owner = LeaseOwner {
            kind: F_OWNER_TID,
            tid: unsafe { libc::gettid() },
        };
        // A live writable handle prevents acquiring a read lease. A later writable
        // open breaks it before proceeding, which fences the decoder under supervision.
        if unsafe { libc::fcntl(held.as_raw_fd(), F_SETOWN_EX, &owner) } != 0
            || unsafe { libc::fcntl(held.as_raw_fd(), libc::F_SETLEASE, libc::F_RDLCK) } != 0
        {
            return Err(Failure::evidence());
        }
        let mut pdf = Self {
            path: RefCell::new(path),
            held,
            identity,
            sha256: String::new(),
            signal,
        };
        let (digest, format) = pdf.measure()?;
        if !format {
            return Err(Failure::evidence());
        }
        pdf.sha256 = digest;
        pdf.check()?;
        Ok(pdf)
    }

    pub(super) fn digest(&self) -> &str {
        &self.sha256
    }

    pub(super) fn identity(&self) -> (u64, u64) {
        self.identity
    }

    pub(super) fn descriptor(&self) -> RawFd {
        self.held.as_raw_fd()
    }

    pub(super) fn alive(&self) -> Result<(), Failure> {
        if file_identity(&self.path.borrow()).map_err(|_| Failure::custody())? != self.identity
            || LeaseSignal::pending().map_err(|_| Failure::custody())?
            || unsafe { libc::fcntl(self.descriptor(), libc::F_GETLEASE) } != libc::F_RDLCK
        {
            return Err(Failure::custody());
        }
        Ok(())
    }

    pub(super) fn rebind(&self, path: PathBuf) -> Result<(), Failure> {
        if file_identity(&path).map_err(|_| Failure::custody())? != self.identity {
            return Err(Failure::custody());
        }
        *self.path.borrow_mut() = path;
        self.check()
    }

    pub(super) fn check(&self) -> Result<(), Failure> {
        let (actual, format) = self.measure().map_err(|_| Failure::custody())?;
        if actual != self.sha256 || !format {
            return Err(Failure::custody());
        }
        Ok(())
    }

    fn measure(&self) -> Result<(String, bool), Failure> {
        self.alive()?;
        let length = self.held.metadata()?.len();
        if !(12..=Limits::PDF).contains(&length) {
            return Err(Failure::evidence());
        }
        let mut data = [0; 65536];
        let mut hash = Sha256::new();
        let mut offset = 0;
        while offset < length {
            let count = self.held.read_at(&mut data, offset)?;
            if count == 0 || count as u64 + offset > length {
                return Err(Failure::custody());
            }
            hash.update(&data[..count]);
            offset += count as u64;
        }
        let mut header = [0; 5];
        let mut footer = [0; 64];
        let footer_len = usize::try_from(length.min(64)).expect("bounded PDF tail");
        self.held.read_exact_at(&mut header, 0)?;
        self.held
            .read_exact_at(&mut footer[..footer_len], length - footer_len as u64)?;
        self.alive()?;
        Ok((
            format!("{:x}", hash.finalize()),
            &header == b"%PDF-" && footer[..footer_len].trim_ascii_end().ends_with(b"%%EOF"),
        ))
    }
}

impl Drop for Pdf {
    fn drop(&mut self) {
        unsafe {
            libc::fcntl(self.descriptor(), libc::F_SETLEASE, libc::F_UNLCK);
        }
        self.signal.discard_lease_notification();
    }
}

#[test]
fn held_pdf_refuses_a_write_open_and_fences_the_lease_break() {
    use crate::contract::EndReason;
    use std::{fs, fs::OpenOptions, os::unix::fs::OpenOptionsExt};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("original.pdf");
    let bytes = b"%PDF-1.7\nSynthetic lease fixture\n%%EOF\n";
    fs::write(&path, bytes).unwrap();
    let pdf = Pdf::acquire(path.clone()).unwrap();
    pdf.check().unwrap();
    let denied = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&path)
        .unwrap_err();
    assert_eq!(denied.kind(), io::ErrorKind::WouldBlock);
    assert_eq!(
        pdf.check().unwrap_err().reason,
        EndReason::CustodyUnconfirmed
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    drop(pdf);
    assert!(OpenOptions::new().write(true).open(path).is_ok());
}
