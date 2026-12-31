//! Hold the current compatibility location before opening application History.
//! A separate recovery owner must qualify and publish any replacement generation.
use super::types::{Result, unavailable};
use crate::store_file;
use std::{
    fs,
    io::ErrorKind,
    path::Path,
    time::{Duration, Instant},
};

pub(super) const LEGACY_DATABASE: &str = "goal-agent.sqlite3";
const RECOVERY_CONTROL: &str = "application-history-recovery";
/// How long one opening waits for another process's save to finish.
pub(super) const OTHER_SAVE_WAIT: Duration = Duration::from_secs(1);

pub(super) struct LegacyHistoryAdmission<'a> {
    root: &'a Path,
    #[cfg(target_os = "linux")]
    directory: fs::File,
}

impl<'a> LegacyHistoryAdmission<'a> {
    pub(super) fn acquire(root: &'a Path) -> Result<Option<Self>> {
        if !store_file::directory_exists(root).map_err(|_| unavailable())? {
            return Ok(None);
        }
        #[cfg(target_os = "linux")]
        let directory = {
            use std::os::unix::fs::OpenOptionsExt;
            let directory = fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(root)
                .map_err(|_| unavailable())?;
            // Enroll upgraded opens in the directory barrier without creating a
            // marker or holding another descriptor for SQLite's main file.
            directory.try_lock_shared().map_err(|_| unavailable())?;
            directory
        };
        let admission = Self {
            root,
            #[cfg(target_os = "linux")]
            directory,
        };
        admission.check()?;
        Ok(Some(admission))
    }

    pub(super) fn check(&self) -> Result<()> {
        if !store_file::directory_exists(self.root).map_err(|_| unavailable())? {
            return Err(unavailable());
        }
        #[cfg(target_os = "linux")]
        {
            use std::os::unix::fs::MetadataExt;
            let original = self.directory.metadata().map_err(|_| unavailable())?;
            let named = fs::symlink_metadata(self.root).map_err(|_| unavailable())?;
            if (original.dev(), original.ino()) != (named.dev(), named.ino()) {
                return Err(unavailable());
            }
        }
        // Every recovery state is held until the separate owner can verify a
        // published current generation. Absence of the old main is not a fallback.
        self.require_absent(RECOVERY_CONTROL)
    }

    #[cfg(target_os = "linux")]
    fn require_absent(&self, name: &str) -> Result<()> {
        use std::{ffi::CString, mem::MaybeUninit, os::fd::AsRawFd};
        let name = CString::new(name).map_err(|_| unavailable())?;
        let mut metadata = MaybeUninit::<libc::stat>::uninit();
        if unsafe {
            libc::fstatat(
                self.directory.as_raw_fd(),
                name.as_ptr(),
                metadata.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        } != 0
            && std::io::Error::last_os_error().kind() == ErrorKind::NotFound
        {
            return Ok(());
        }
        Err(unavailable())
    }

    #[cfg(not(target_os = "linux"))]
    fn require_absent(&self, name: &str) -> Result<()> {
        match fs::symlink_metadata(self.root.join(name)) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            _ => Err(unavailable()),
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn held_directory(&self) -> &fs::File {
        &self.directory
    }

    #[cfg(target_os = "linux")]
    pub(super) fn hold_legacy_main(&self) -> Result<Option<fs::File>> {
        use std::os::fd::{AsRawFd, FromRawFd};
        self.check()?;
        let raw = unsafe {
            libc::openat(
                self.directory.as_raw_fd(),
                c"goal-agent.sqlite3".as_ptr(),
                libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if raw < 0 {
            if std::io::Error::last_os_error().kind() == ErrorKind::NotFound
                && !self.existing_legacy_main()?
            {
                return Ok(None);
            }
            return Err(unavailable());
        }
        let original = unsafe { fs::File::from_raw_fd(raw) };
        self.check()?;
        Ok(Some(original))
    }

    pub(super) fn existing_legacy_main(&self) -> Result<bool> {
        self.check()?;
        self.wait_for_other_save()?;
        for sidecar in ["goal-agent.sqlite3-wal", "goal-agent.sqlite3-shm"] {
            self.require_absent(sidecar)?;
        }
        match fs::symlink_metadata(self.root.join(LEGACY_DATABASE)) {
            Ok(metadata) if metadata.is_file() => Ok(true),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
            _ => Err(unavailable()),
        }
    }

    /// A save keeps its journal until it ends. One that stays is not waited for again.
    fn wait_for_other_save(&self) -> Result<()> {
        let until = Instant::now() + OTHER_SAVE_WAIT;
        loop {
            match self.require_absent("goal-agent.sqlite3-journal") {
                Err(_) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                result => return result,
            }
        }
    }
}

#[cfg(test)]
mod tests;
