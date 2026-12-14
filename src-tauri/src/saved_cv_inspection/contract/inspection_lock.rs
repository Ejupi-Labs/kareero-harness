//! The inspection writer and the independent profile reader share one lock identity.
use std::{
    fs::File,
    io::{self, Read, Seek, Write},
};

pub(crate) struct InspectionFileLock {
    pub(crate) file: File,
}

impl InspectionFileLock {
    pub(crate) fn acquire(file: File, passive: bool) -> io::Result<Self> {
        #[cfg(windows)]
        ranges::acquire(&file, passive)?;
        #[cfg(not(windows))]
        if passive {
            file.try_lock()?;
        } else {
            file.lock()?;
        }
        Ok(Self { file })
    }

    pub(crate) fn nonce_bytes(&self) -> io::Result<Vec<u8>> {
        let mut file = &self.file;
        file.rewind()?;
        let mut bytes = Vec::new();
        file.take(17).read_to_end(&mut bytes)?;
        Ok(bytes)
    }

    pub(crate) fn initialize(&mut self, nonce: &[u8; 16]) -> io::Result<()> {
        if self.file.metadata()?.len() != 0 {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        self.file.rewind()?;
        self.file.write_all(nonce)?;
        self.file.sync_all()?;
        #[cfg(windows)]
        ranges::publish_nonce(&self.file)?;
        if self.nonce_bytes()? != nonce {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    }
}

impl Drop for InspectionFileLock {
    fn drop(&mut self) {
        // Release explicitly even if a child inherited this open file description.
        #[cfg(windows)]
        ranges::release(&self.file);
        #[cfg(not(windows))]
        let _ = self.file.unlock();
    }
}

#[cfg(windows)]
mod ranges {
    use std::{fs::File, io, os::windows::io::AsRawHandle};
    use windows_sys::Win32::{
        Storage::FileSystem::{
            LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx, UnlockFileEx,
        },
        System::IO::{OVERLAPPED, OVERLAPPED_0, OVERLAPPED_0_0},
    };

    // Windows enforces locks even for another handle in the same process. Keep the
    // exclusive writer byte well beyond the bounded nonce read. Locking beyond EOF
    // does not extend the file, and a whole-file lock still excludes this writer.
    const WRITER: Range = Range {
        offset_high: 1,
        bytes: 1,
    };
    const NONCE: Range = Range {
        offset_high: 0,
        bytes: 17,
    };

    struct Range {
        offset_high: u32,
        bytes: u32,
    }

    impl Range {
        fn offset(&self) -> OVERLAPPED {
            OVERLAPPED {
                Anonymous: OVERLAPPED_0 {
                    Anonymous: OVERLAPPED_0_0 {
                        Offset: 0,
                        OffsetHigh: self.offset_high,
                    },
                },
                ..OVERLAPPED::default()
            }
        }

        fn lock(&self, file: &File, exclusive: bool, passive: bool) -> io::Result<()> {
            let mut flags = if exclusive {
                LOCKFILE_EXCLUSIVE_LOCK
            } else {
                0
            };
            if passive {
                flags |= LOCKFILE_FAIL_IMMEDIATELY;
            }
            // SAFETY: the live file is opened for synchronous I/O. The initialized
            // offset and the handle remain valid for the duration of this call.
            let ok = unsafe {
                LockFileEx(
                    file.as_raw_handle(),
                    flags,
                    0,
                    self.bytes,
                    0,
                    &mut self.offset(),
                )
            };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }

        fn unlock(&self, file: &File) -> io::Result<()> {
            // SAFETY: the same live synchronous handle, length and starting offset
            // identify the range acquired above.
            let ok =
                unsafe { UnlockFileEx(file.as_raw_handle(), 0, self.bytes, 0, &mut self.offset()) };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
    }

    pub(super) fn acquire(file: &File, passive: bool) -> io::Result<()> {
        WRITER.lock(file, true, passive)?;
        let result = file
            .metadata()
            .and_then(|info| NONCE.lock(file, info.len() == 0, passive));
        if result.is_err() {
            let _ = WRITER.unlock(file);
        }
        result
    }

    pub(super) fn publish_nonce(file: &File) -> io::Result<()> {
        // LockFileEx permits the same handle to overlay a shared lock on its own
        // exclusive range. The first unlock releases the exclusive lock. Readers
        // can now verify the nonce, but writes and rival admissions stay blocked.
        NONCE.lock(file, false, true)?;
        NONCE.unlock(file)
    }

    pub(super) fn release(file: &File) {
        let _ = NONCE.unlock(file);
        let _ = WRITER.unlock(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, OpenOptions};

    #[test]
    fn named_nonce_read_keeps_exclusive_admission_until_the_original_guard_drops() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("inspection.lock");
        let open = || {
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .unwrap()
        };
        let initial = File::create_new(&path).unwrap();
        let mut guard = InspectionFileLock::acquire(initial, false).unwrap();
        assert!(InspectionFileLock::acquire(open(), true).is_err());
        let nonce = [0x53; 16];
        guard.initialize(&nonce).unwrap();
        assert_eq!(fs::read(&path).unwrap(), nonce);
        assert!(InspectionFileLock::acquire(open(), true).is_err());
        assert!(open().try_lock().is_err());
        #[cfg(windows)]
        assert!(open().write_all(&[0x55]).is_err());
        assert_eq!(guard.nonce_bytes().unwrap(), nonce);
        let duplicate = guard.file.try_clone().unwrap();
        drop(guard);
        let next = InspectionFileLock::acquire(open(), true).unwrap();
        assert_eq!(next.nonce_bytes().unwrap(), nonce);
        assert_eq!(fs::read(&path).unwrap(), nonce);
        drop(duplicate);
    }
}
